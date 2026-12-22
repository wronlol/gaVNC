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
    AuthRequired {
        reply_tx: oneshot::Sender<Option<String>>,
        error_message: Option<String>,
    },
    Disconnected,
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

/// Runs an asynchronous VNC client session for the given profile.
pub async fn run_vnc_session(
    profile: ConnectionProfile,
    password: Option<String>,
    mut cmd_rx: mpsc::UnboundedReceiver<SessionCommand>,
    evt_tx: mpsc::UnboundedSender<SessionEvent>,
) {
    let addr = profile.address();
    let mut current_password = password;

    let vnc = loop {
        let stream = match TcpStream::connect(&addr).await {
            Ok(s) => {
                let _ = s.set_nodelay(true);
                s
            }
            Err(e) => {
                let _ = evt_tx.send(SessionEvent::Error(format!("TCP connect failed: {e}")));
                let _ = evt_tx.send(SessionEvent::Disconnected);
                return;
            }
        };

        let pw_opt = current_password.take();
        let evt_tx_auth = evt_tx.clone();
        let auth_attempted = Arc::new(AtomicBool::new(false));
        let auth_attempted_cb = Arc::clone(&auth_attempted);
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
                    Ok(Some(pw)) => Ok(pw),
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

        match connector.build() {
            Ok(state) => match state.try_start().await {
                Ok(started) => match started.finish() {
                    Ok(client) => break client,
                    Err(e) => {
                        let _ = evt_tx.send(SessionEvent::Error(format!("RFB finish failed: {e}")));
                        let _ = evt_tx.send(SessionEvent::Disconnected);
                        return;
                    }
                },
                Err(VncError::NoPassword) => {
                    let _ = evt_tx.send(SessionEvent::Disconnected);
                    return;
                }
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
                        let _ = evt_tx.send(SessionEvent::Disconnected);
                        return;
                    }
                    match reply_rx.await {
                        Ok(Some(new_pw)) => {
                            current_password = Some(new_pw);
                            continue;
                        }
                        _ => {
                            let _ = evt_tx.send(SessionEvent::Disconnected);
                            return;
                        }
                    }
                }
                Err(e) => {
                    let _ = evt_tx.send(SessionEvent::Error(format!(
                        "RFB handshake/auth failed: {e}"
                    )));
                    let _ = evt_tx.send(SessionEvent::Disconnected);
                    return;
                }
            },
            Err(e) => {
                let _ = evt_tx.send(SessionEvent::Error(format!("Connector build failed: {e}")));
                let _ = evt_tx.send(SessionEvent::Disconnected);
                return;
            }
        }
    };

    let mut refresh_tick = tokio::time::interval(Duration::from_millis(33));
    let mut stats_tick = tokio::time::interval(Duration::from_secs(1));
    let mut frame_count: u32 = 0;
    let mut byte_count: usize = 0;
    let mut last_stats = Instant::now();
    let mut announced_connect = false;

    loop {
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
                        break;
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
                                let _ = evt_tx.send(SessionEvent::Error(msg));
                                break;
                            }
                            _ => {}
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        let _ = evt_tx.send(SessionEvent::Error(format!("VNC stream error: {e}")));
                        break;
                    }
                }
            }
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
}
