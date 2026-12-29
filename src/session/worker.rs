use crate::config::profile::{ConnectionProfile, QualityPreset};
use crate::input::keymap::char_to_keysym;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use vnc::{PixelFormat, VncConnector, VncEncoding, VncError, VncEvent, X11Event};

/// Commands sent from the UI thread to the background VNC session task.
#[derive(Debug)]
pub enum SessionCommand {
    KeyEvent { keysym: u32, down: bool },
    PointerEvent { x: u16, y: u16, buttons: u8 },
    SendClipboard(String),
    PasteAsKeystrokes(String),
    Disconnect,
}

/// Events emitted by the background VNC session task to the UI thread.
#[derive(Debug)]
pub enum SessionEvent {
    Connected {
        width: u16,
        height: u16,
        server_name: String,
    },
    FramebufferRect {
        x: u16,
        y: u16,
        width: u16,
        height: u16,
        rgba: Vec<u8>,
    },
    CopyRect {
        src_x: u16,
        src_y: u16,
        dst_x: u16,
        dst_y: u16,
        width: u16,
        height: u16,
    },
    Resized {
        width: u16,
        height: u16,
    },
    RemoteClipboard(String),
    Stats {
        fps: f32,
        kbps: f32,
    },
    Error(String),
    Reconnecting {
        attempt: u32,
        max_attempts: u32,
        delay_secs: u64,
    },
    AuthRequired {
        reply_tx: oneshot::Sender<Option<String>>,
        error_message: Option<String>,
    },
    Disconnected,
}

const RECONNECT_DELAYS_SECS: [u64; 5] = [2, 3, 5, 8, 12];

/// Returns the backoff delay for a 1-based reconnect attempt, or `None` when retries are exhausted.
fn reconnect_delay(attempt: u32) -> Option<Duration> {
    if attempt == 0 {
        return None;
    }
    RECONNECT_DELAYS_SECS
        .get((attempt - 1) as usize)
        .map(|&secs| Duration::from_secs(secs))
}

/// Sleeps for `delay` unless the UI sends `Disconnect` or closes the command channel.
async fn wait_for_reconnect(
    cmd_rx: &mut mpsc::UnboundedReceiver<SessionCommand>,
    delay: Duration,
) -> bool {
    let sleep = tokio::time::sleep(delay);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            _ = &mut sleep => return true,
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(SessionCommand::Disconnect) | None => return false,
                    // Ignore input commands sent while waiting to reconnect.
                    Some(_) => {}
                }
            }
        }
    }
}

enum ConnectOutcome {
    Connected(vnc::VncClient, Option<String>),
    Cancelled,
    Failed(String),
}

async fn connect_and_authenticate(
    profile: &ConnectionProfile,
    initial_password: Option<String>,
    evt_tx: &mpsc::UnboundedSender<SessionEvent>,
) -> ConnectOutcome {
    let addr = profile.address();
    let mut current_password = initial_password;

    loop {
        let stream = match TcpStream::connect(&addr).await {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                s
            }
            Err(e) => return ConnectOutcome::Failed(format!("TCP connect failed: {e}")),
        };

        let pw_opt = current_password.clone();
        let evt_tx_auth = evt_tx.clone();
        let auth_attempted = Arc::new(AtomicBool::new(false));
        let auth_attempted_cb = Arc::clone(&auth_attempted);
        let supplied_pw = Arc::new(tokio::sync::Mutex::new(pw_opt.clone()));
        let supplied_pw_cb = Arc::clone(&supplied_pw);

        let mut connector = VncConnector::new(stream)
            .set_auth_method(async move {
                auth_attempted_cb.store(true, Ordering::SeqCst);
                if let Some(pw) = pw_opt {
                    return Ok(pw);
                }
                let (reply_tx, reply_rx) = oneshot::channel();
                if evt_tx_auth
                    .send(SessionEvent::AuthRequired {
                        reply_tx,
                        error_message: None,
                    })
                    .is_err()
                {
                    return Err(VncError::NoPassword);
                }
                match reply_rx.await {
                    Ok(Some(pw)) => {
                        *supplied_pw_cb.lock().await = Some(pw.clone());
                        Ok(pw)
                    }
                    _ => Err(VncError::NoPassword),
                }
            })
            .allow_shared(profile.shared_session)
            .set_pixel_format(PixelFormat::rgba());

        connector = match profile.quality {
            QualityPreset::Lossless => connector
                .add_encoding(VncEncoding::Zrle)
                .add_encoding(VncEncoding::CopyRect)
                .add_encoding(VncEncoding::Raw),
            QualityPreset::Balanced | QualityPreset::Auto => connector
                .add_encoding(VncEncoding::Tight)
                .add_encoding(VncEncoding::Zrle)
                .add_encoding(VncEncoding::CopyRect)
                .add_encoding(VncEncoding::Raw),
            QualityPreset::LowBandwidth => connector
                .add_encoding(VncEncoding::Tight)
                .add_encoding(VncEncoding::Zrle)
                .add_encoding(VncEncoding::CopyRect),
        };
        // Negotiate CursorPseudo so the server stops baking the remote cursor into
        // the framebuffer. SetCursor events are intentionally ignored so only the
        // local Windows cursor is visible.
        connector = connector.add_encoding(VncEncoding::CursorPseudo);

        match connector.build() {
            Ok(state) => match state.try_start().await {
                Ok(started) => match started.finish() {
                    Ok(client) => {
                        let used_pw = supplied_pw.lock().await.clone();
                        return ConnectOutcome::Connected(client, used_pw);
                    }
                    Err(e) => return ConnectOutcome::Failed(format!("RFB finish failed: {e}")),
                },
                Err(VncError::NoPassword) => return ConnectOutcome::Cancelled,
                Err(e) if is_auth_failure(&e, auth_attempted.load(Ordering::SeqCst)) => {
                    // Prompt the user BEFORE opening a new TCP connection to avoid
                    // triggering server-side rejection / brute-force lockout and idle sockets.
                    let (reply_tx, reply_rx) = oneshot::channel();
                    if evt_tx
                        .send(SessionEvent::AuthRequired {
                            reply_tx,
                            error_message: Some("Incorrect password. Please try again.".into()),
                        })
                        .is_err()
                    {
                        return ConnectOutcome::Cancelled;
                    }
                    match reply_rx.await {
                        Ok(Some(new_pw)) => {
                            current_password = Some(new_pw);
                            continue;
                        }
                        _ => return ConnectOutcome::Cancelled,
                    }
                }
                Err(e) => {
                    return ConnectOutcome::Failed(format!("RFB handshake/auth failed: {e}"));
                }
            },
            Err(e) => return ConnectOutcome::Failed(format!("Connector build failed: {e}")),
        }
    }
}

fn is_auth_failure(err: &VncError, auth_attempted: bool) -> bool {
    match err {
        VncError::WrongPassword => true,
        VncError::General(_) if auth_attempted => true,
        _ => {
            let msg = err.to_string().to_ascii_lowercase();
            msg.contains("password") || msg.contains("auth")
        }
    }
}

/// Runs an asynchronous VNC client session for the given profile, automatically
/// reconnecting with backoff if an established connection drops unexpectedly.
pub async fn run_vnc_session(
    profile: ConnectionProfile,
    password: Option<String>,
    mut cmd_rx: mpsc::UnboundedReceiver<SessionCommand>,
    evt_tx: mpsc::UnboundedSender<SessionEvent>,
) {
    let max_attempts = RECONNECT_DELAYS_SECS.len() as u32;
    let mut ever_connected = false;
    let mut reconnect_attempt: u32 = 0;
    let mut last_good_password = password;

    'session: loop {
        let vnc = match connect_and_authenticate(&profile, last_good_password.clone(), &evt_tx).await
        {
            ConnectOutcome::Connected(client, used_pw) => {
                ever_connected = true;
                reconnect_attempt = 0;
                last_good_password = used_pw;
                client
            }
            ConnectOutcome::Cancelled => break 'session,
            ConnectOutcome::Failed(err) => {
                if !ever_connected {
                    let _ = evt_tx.send(SessionEvent::Error(err));
                    break 'session;
                }
                reconnect_attempt += 1;
                if let Some(delay) = reconnect_delay(reconnect_attempt) {
                    let _ = evt_tx.send(SessionEvent::Reconnecting {
                        attempt: reconnect_attempt,
                        max_attempts,
                        delay_secs: delay.as_secs(),
                    });
                    if !wait_for_reconnect(&mut cmd_rx, delay).await {
                        break 'session;
                    }
                    continue 'session;
                } else {
                    let _ = evt_tx.send(SessionEvent::Error(format!(
                        "Connection lost. Failed to reconnect after {max_attempts} attempts: {err}"
                    )));
                    break 'session;
                }
            }
        };

        let mut refresh_tick = tokio::time::interval(Duration::from_millis(33));
        let mut stats_tick = tokio::time::interval(Duration::from_secs(1));
        let mut frame_count: u32 = 0;
        let mut byte_count: usize = 0;
        let mut last_stats = Instant::now();
        let mut announced_connect = false;

        let drop_reason: Option<String> = loop {
            tokio::select! {
                maybe_cmd = cmd_rx.recv() => {
                    match maybe_cmd {
                        Some(SessionCommand::KeyEvent { keysym, down }) => {
                            let _ = vnc.input(X11Event::KeyEvent((keysym, down).into())).await;
                        }
                        Some(SessionCommand::PointerEvent { x, y, buttons }) => {
                            let _ = vnc.input(X11Event::PointerEvent((x, y, buttons).into())).await;
                        }
                        Some(SessionCommand::SendClipboard(text)) => {
                            let _ = vnc.input(X11Event::CopyText(text)).await;
                        }
                        Some(SessionCommand::PasteAsKeystrokes(text)) => {
                            for ch in text.chars() {
                                if let Some(ks) = char_to_keysym(ch) {
                                    let _ = vnc.input(X11Event::KeyEvent((ks, true).into())).await;
                                    let _ = vnc.input(X11Event::KeyEvent((ks, false).into())).await;
                                }
                            }
                        }
                        Some(SessionCommand::Disconnect) | None => {
                            let _ = vnc.close().await;
                            break None;
                        }
                    }
                }
                _ = refresh_tick.tick() => {
                    let _ = vnc.input(X11Event::Refresh).await;
                }
                _ = stats_tick.tick() => {
                    let elapsed = last_stats.elapsed().as_secs_f32().max(0.001);
                    let fps = frame_count as f32 / elapsed;
                    let kbps = (byte_count as f32 * 8.0 / 1000.0) / elapsed;
                    frame_count = 0;
                    byte_count = 0;
                    last_stats = Instant::now();
                    let _ = evt_tx.send(SessionEvent::Stats { fps, kbps });
                }
                res = vnc.poll_event() => {
                    match res {
                        Ok(Some(event)) => {
                            match event {
                                VncEvent::SetResolution(screen) => {
                                    if !announced_connect {
                                        announced_connect = true;
                                        let _ = evt_tx.send(SessionEvent::Connected {
                                            width: screen.width,
                                            height: screen.height,
                                            server_name: vnc.server_name().trim().to_string(),
                                        });
                                    } else {
                                        let _ = evt_tx.send(SessionEvent::Resized {
                                            width: screen.width,
                                            height: screen.height,
                                        });
                                    }
                                }
                                VncEvent::RawImage(rect, data) => {
                                    frame_count += 1;
                                    byte_count += data.len();
                                    let _ = evt_tx.send(SessionEvent::FramebufferRect {
                                        x: rect.x,
                                        y: rect.y,
                                        width: rect.width,
                                        height: rect.height,
                                        rgba: data,
                                    });
                                }
                                VncEvent::Copy(dst, src) => {
                                    frame_count += 1;
                                    let _ = evt_tx.send(SessionEvent::CopyRect {
                                        src_x: src.x,
                                        src_y: src.y,
                                        dst_x: dst.x,
                                        dst_y: dst.y,
                                        width: dst.width,
                                        height: dst.height,
                                    });
                                }
                                VncEvent::Text(text) => {
                                    let _ = evt_tx.send(SessionEvent::RemoteClipboard(text));
                                }
                                VncEvent::SetPixelFormat(_) | VncEvent::Bell | VncEvent::SetCursor(_, _) => {}
                                VncEvent::Error(msg) => {
                                    break Some(msg);
                                }
                                _ => {}
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            break Some(format!("VNC stream error: {e}"));
                        }
                    }
                }
            }
        };

        let Some(reason) = drop_reason else {
            break 'session;
        };

        reconnect_attempt += 1;
        if let Some(delay) = reconnect_delay(reconnect_attempt) {
            let _ = evt_tx.send(SessionEvent::Reconnecting {
                attempt: reconnect_attempt,
                max_attempts,
                delay_secs: delay.as_secs(),
            });
            if !wait_for_reconnect(&mut cmd_rx, delay).await {
                break 'session;
            }
            continue 'session;
        } else {
            let _ = evt_tx.send(SessionEvent::Error(format!(
                "Connection lost. Failed to reconnect after {max_attempts} attempts: {reason}"
            )));
            break 'session;
        }
    }

    let _ = evt_tx.send(SessionEvent::Disconnected);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_rfb38_rejected_after_auth_attempt() {
        let err = VncError::General("Your connection has been rejected".into());
        assert!(is_auth_failure(&err, true));
        assert!(!is_auth_failure(&err, false));
        assert!(is_auth_failure(&VncError::WrongPassword, false));
    }

    #[test]
    fn reconnect_backoff_terminates_after_max_attempts() {
        assert_eq!(reconnect_delay(0), None);
        assert_eq!(reconnect_delay(1), Some(Duration::from_secs(2)));
        assert_eq!(reconnect_delay(5), Some(Duration::from_secs(12)));
        assert_eq!(reconnect_delay(6), None);
    }
}
