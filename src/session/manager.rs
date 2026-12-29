use super::worker::{run_vnc_session, SessionCommand, SessionEvent};
use crate::clipboard::ClipboardBridge;
use crate::config::history::HistoryStore;
use crate::config::profile::{ConnectionProfile, ScalingMode};
use crate::config::thumbnails;
use eframe::egui;
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

/// Current connection state of a VNC tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connecting,
    Connected,
    Reconnecting {
        attempt: u32,
        max_attempts: u32,
        delay_secs: u64,
    },
    Error(String),
    Disconnected,
}

/// Live performance metrics for the HUD overlay.
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionStats {
    pub fps: f32,
    pub kbps: f32,
}

/// Pending interactive password prompt requested by a VNC server.
pub struct PendingAuth {
    pub reply_tx: oneshot::Sender<Option<String>>,
    pub password_input: String,
    pub remember: bool,
    pub focused_once: bool,
    pub error_message: Option<String>,
}

/// Represents a single open VNC session tab.
pub struct VncSession {
    pub tab_id: Uuid,
    pub profile: ConnectionProfile,
    pub status: ConnectionStatus,
    pub pending_auth: Option<PendingAuth>,
    pub fb_width: u16,
    pub fb_height: u16,
    pub framebuffer: Vec<u8>,
    pub texture: Option<egui::TextureHandle>,
    pub dirty: bool,
    pub view_only: bool,
    pub scaling: ScalingMode,
    pub keyboard_grab: bool,
    pub stats: SessionStats,
    pub cmd_tx: mpsc::UnboundedSender<SessionCommand>,
    pub evt_rx: mpsc::UnboundedReceiver<SessionEvent>,
}

impl VncSession {
    /// Sends an X11 key press/release if not in view-only mode.
    pub fn send_key(&self, keysym: u32, down: bool) {
        if !self.view_only {
            let _ = self.cmd_tx.send(SessionCommand::KeyEvent { keysym, down });
        }
    }

    /// Sends a pointer position & button mask if not in view-only mode.
    pub fn send_pointer(&self, x: u16, y: u16, buttons: u8) {
        if !self.view_only {
            let _ = self
                .cmd_tx
                .send(SessionCommand::PointerEvent { x, y, buttons });
        }
    }

    /// Sends a full-frame screenshot to the OS clipboard or saves it to disk.
    pub fn save_screenshot_png(&self, path: &std::path::Path) -> anyhow::Result<()> {
        if self.fb_width == 0 || self.fb_height == 0 {
            anyhow::bail!("No framebuffer available yet");
        }
        let img = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
            self.fb_width as u32,
            self.fb_height as u32,
            self.framebuffer.clone(),
        )
        .ok_or_else(|| anyhow::anyhow!("Invalid framebuffer"))?;
        img.save(path)?;
        Ok(())
    }

    fn resize_framebuffer(&mut self, width: u16, height: u16) {
        self.fb_width = width;
        self.fb_height = height;
        self.framebuffer = vec![0; (width as usize) * (height as usize) * 4];
        self.texture = None;
        self.dirty = true;
    }

    fn blit_rect(&mut self, x: u16, y: u16, w: u16, h: u16, rgba: &[u8]) {
        if self.fb_width == 0 || self.fb_height == 0 {
            return;
        }
        let fb_w = self.fb_width as usize;
        let fb_h = self.fb_height as usize;
        let rx = x as usize;
        let ry = y as usize;
        let rw = w as usize;
        let rh = h as usize;

        for row in 0..rh {
            let dst_y = ry + row;
            if dst_y >= fb_h {
                break;
            }
            let src_start = row * rw * 4;
            let copy_w = rw.min(fb_w.saturating_sub(rx));
            let src_end = src_start + copy_w * 4;
            if src_end > rgba.len() {
                break;
            }
            let dst_start = (dst_y * fb_w + rx) * 4;
            self.framebuffer[dst_start..dst_start + copy_w * 4]
                .copy_from_slice(&rgba[src_start..src_end]);
        }
        self.dirty = true;
    }

    fn copy_rect(&mut self, sx: u16, sy: u16, dx: u16, dy: u16, w: u16, h: u16) {
        if self.fb_width == 0 || self.fb_height == 0 {
            return;
        }
        let fb_w = self.fb_width as usize;
        let rw = w as usize;
        let rh = h as usize;
        let mut temp = vec![0u8; rw * rh * 4];
        for row in 0..rh {
            let src_start = ((sy as usize + row) * fb_w + sx as usize) * 4;
            let dst_start = row * rw * 4;
            if src_start + rw * 4 <= self.framebuffer.len() {
                temp[dst_start..dst_start + rw * 4]
                    .copy_from_slice(&self.framebuffer[src_start..src_start + rw * 4]);
            }
        }
        self.blit_rect(dx, dy, w, h, &temp);
    }

    /// Uploads the framebuffer to an `egui::TextureHandle` when dirty.
    pub fn ensure_texture(&mut self, ctx: &egui::Context) -> Option<&egui::TextureHandle> {
        if self.fb_width == 0 || self.fb_height == 0 {
            return None;
        }
        if self.dirty || self.texture.is_none() {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [self.fb_width as usize, self.fb_height as usize],
                &self.framebuffer,
            );
            match &mut self.texture {
                Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.texture = Some(ctx.load_texture(
                        format!("vnc_fb_{}", self.tab_id),
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
            self.dirty = false;
        }
        self.texture.as_ref()
    }
}

/// Coordinates all open VNC session tabs and polls their background tasks.
pub struct SessionManager {
    pub runtime: Runtime,
    pub sessions: Vec<VncSession>,
    pub active_tab: Option<usize>, // None = Home / Launcher tab
}

impl SessionManager {
    pub fn new() -> anyhow::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()?;
        Ok(Self {
            runtime,
            sessions: Vec::new(),
            active_tab: None,
        })
    }

    /// Spawns a new VNC session tab and switches focus to it.
    pub fn open_session(&mut self, profile: ConnectionProfile, password: Option<String>) {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (evt_tx, evt_rx) = mpsc::unbounded_channel();

        let session = VncSession {
            tab_id: Uuid::new_v4(),
            view_only: profile.view_only,
            scaling: profile.scaling,
            profile: profile.clone(),
            status: ConnectionStatus::Connecting,
            pending_auth: None,
            fb_width: 0,
            fb_height: 0,
            framebuffer: Vec::new(),
            texture: None,
            dirty: false,
            keyboard_grab: false,
            stats: SessionStats::default(),
            cmd_tx,
            evt_rx,
        };

        self.runtime
            .spawn(run_vnc_session(profile, password, cmd_rx, evt_tx));

        self.sessions.push(session);
        self.active_tab = Some(self.sessions.len() - 1);
    }

    /// Closes a tab, saves its last-screen thumbnail, and disconnects cleanly.
    pub fn close_tab(&mut self, index: usize, history: &HistoryStore) {
        if index >= self.sessions.len() {
            return;
        }
        let session = self.sessions.remove(index);
        let save_thumb = session
            .profile
            .save_thumbnail
            .unwrap_or(history.settings.save_thumbnails_by_default);
        if save_thumb && session.fb_width > 0 && session.fb_height > 0 {
            let _ = thumbnails::save_thumbnail(
                session.profile.id,
                session.fb_width as u32,
                session.fb_height as u32,
                &session.framebuffer,
            );
        }
        let _ = session.cmd_tx.send(SessionCommand::Disconnect);

        if self.sessions.is_empty() {
            self.active_tab = None;
        } else if let Some(active) = self.active_tab {
            if active == index {
                self.active_tab = Some(index.saturating_sub(1));
            } else if active > index {
                self.active_tab = Some(active - 1);
            }
        }
    }

    /// Polls all active sessions for RFB events and syncs clipboard.
    pub fn poll_all(
        &mut self,
        ctx: &egui::Context,
        history: &mut HistoryStore,
        clipboard: &mut ClipboardBridge,
    ) {
        // Forward local clipboard changes to the active session if enabled
        if history.settings.clipboard_sync_enabled {
            if let Some(active_idx) = self.active_tab {
                if let Some(session) = self.sessions.get(active_idx) {
                    if session.status == ConnectionStatus::Connected {
                        if let Some(new_text) = clipboard.poll_local_change() {
                            let _ = session.cmd_tx.send(SessionCommand::SendClipboard(new_text));
                        }
                    }
                }
            }
        }

        let mut needs_repaint = false;
        for (idx, session) in self.sessions.iter_mut().enumerate() {
            while let Ok(evt) = session.evt_rx.try_recv() {
                needs_repaint = true;
                match evt {
                    SessionEvent::Connected {
                        width,
                        height,
                        server_name,
                    } => {
                        session.status = ConnectionStatus::Connected;
                        session.resize_framebuffer(width, height);
                        let remote_name = (!server_name.is_empty()).then_some(server_name);
                        if let Some(name) = &remote_name {
                            session.profile.remote_name = Some(name.clone());
                        }
                        history.record_connected(
                            session.profile.id,
                            Some((width, height)),
                            remote_name,
                        );
                        if history.settings.send_clipboard_on_connect {
                            if let Some(text) = clipboard.read_text() {
                                if !text.is_empty() {
                                    let _ = session.cmd_tx.send(SessionCommand::SendClipboard(text));
                                }
                            }
                        }
                    }
                    SessionEvent::Resized { width, height } => {
                        session.resize_framebuffer(width, height);
                    }
                    SessionEvent::FramebufferRect {
                        x,
                        y,
                        width,
                        height,
                        rgba,
                    } => {
                        session.blit_rect(x, y, width, height, &rgba);
                    }
                    SessionEvent::CopyRect {
                        src_x,
                        src_y,
                        dst_x,
                        dst_y,
                        width,
                        height,
                    } => {
                        session.copy_rect(src_x, src_y, dst_x, dst_y, width, height);
                    }
                    SessionEvent::RemoteClipboard(text) => {
                        if history.settings.clipboard_sync_enabled
                            && self.active_tab == Some(idx)
                        {
                            clipboard.apply_remote_text(&text);
                        }
                    }
                    SessionEvent::Stats { fps, kbps } => {
                        session.stats = SessionStats { fps, kbps };
                    }
                    SessionEvent::Error(msg) => {
                        session.pending_auth = None;
                        session.status = ConnectionStatus::Error(msg);
                    }
                    SessionEvent::Reconnecting {
                        attempt,
                        max_attempts,
                        delay_secs,
                    } => {
                        session.pending_auth = None;
                        session.status = ConnectionStatus::Reconnecting {
                            attempt,
                            max_attempts,
                            delay_secs,
                        };
                    }
                    SessionEvent::AuthRequired {
                        reply_tx,
                        error_message,
                    } => {
                        session.pending_auth = Some(PendingAuth {
                            reply_tx,
                            password_input: String::new(),
                            remember: session.profile.remember_password,
                            focused_once: false,
                            error_message,
                        });
                    }
                    SessionEvent::Disconnected => {
                        session.pending_auth = None;
                        if !matches!(session.status, ConnectionStatus::Error(_)) {
                            session.status = ConnectionStatus::Disconnected;
                        }
                    }
                }
            }
        }

        if needs_repaint {
            ctx.request_repaint();
        } else if !self.sessions.is_empty() {
            // Wake the UI loop regularly while sessions are open so background VNC
            // framebuffer updates appear even when the mouse is not moving.
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
}
