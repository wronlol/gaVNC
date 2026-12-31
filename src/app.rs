use crate::clipboard::ClipboardBridge;
use crate::config::history::HistoryStore;
use crate::config::profile::ConnectionProfile;
use crate::config::vault;
use crate::input::special_keys::StickyModifiers;
use crate::input::win_hook::WinHook;
use crate::session::manager::{ConnectionStatus, SessionManager};
use crate::ui::dialogs::{show_password_prompt_dialog, EditProfileDialog, SettingsDialogState};
use crate::ui::home::{HomeAction, HomeState};
use crate::ui::tab_bar::{show_tab_bar, TabBarAction};
use crate::ui::toolbar::{show_session_toolbar, ToolbarAction};
use crate::ui::viewer::show_viewer_canvas;
use eframe::egui;

/// Top-level `eframe::App` state for `gaVNC`.
pub struct GaVncApp {
    pub history: HistoryStore,
    pub sessions: SessionManager,
    pub clipboard: ClipboardBridge,
    pub home: HomeState,
    pub sticky: StickyModifiers,
    pub is_fullscreen: bool,
    pub settings_dialog: SettingsDialogState,
    pub edit_dialog: Option<EditProfileDialog>,
    pub status_toast: Option<String>,
    pub win_hook: Option<WinHook>,
}

impl GaVncApp {
    pub fn new(initial_target: Option<String>) -> anyhow::Result<Self> {
        let mut history = HistoryStore::load();
        let mut sessions = SessionManager::new()?;

        if let Some(target) = initial_target {
            if let Some(existing) = history.find_by_query(&target).cloned() {
                let pw = if existing.has_saved_password {
                    vault::load_password(existing.id)
                } else {
                    None
                };
                sessions.open_session(existing, pw);
            } else if let Some((host, port)) = ConnectionProfile::parse_address(&target) {
                let profile = ConnectionProfile::new(host, port);
                history.upsert_profile(profile.clone());
                sessions.open_session(profile, None);
            }
        }

        Ok(Self {
            history,
            sessions,
            clipboard: ClipboardBridge::new(),
            home: HomeState::default(),
            sticky: StickyModifiers::default(),
            is_fullscreen: false,
            settings_dialog: SettingsDialogState::default(),
            edit_dialog: None,
            status_toast: None,
            win_hook: WinHook::start(),
        })
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.is_fullscreen = !self.is_fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
    }
}

impl eframe::App for GaVncApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Apply theme preference
        if self.history.settings.dark_mode {
            ctx.set_visuals(egui::Visuals::dark());
        } else {
            ctx.set_visuals(egui::Visuals::light());
        }

        // Global tab / fullscreen shortcuts (skipped when a modal dialog or password prompt is open)
        let modal_open = self.edit_dialog.is_some()
            || self.settings_dialog.open
            || self
                .sessions
                .active_tab
                .and_then(|idx| self.sessions.sessions.get(idx))
                .is_some_and(|s| s.pending_auth.is_some());

        if !modal_open {
            if self.history.settings.f11_toggles_fullscreen
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F11))
            {
                self.toggle_fullscreen(&ctx);
            }

            if self.history.settings.ctrl_w_closes_tab
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::W))
            {
                if let Some(idx) = self.sessions.active_tab {
                    if let Some(s) = self.sessions.sessions.get(idx) {
                        self.home.invalidate_thumbnail(s.profile.id);
                    }
                    self.sessions.close_tab(idx, &self.history);
                }
            }

            if self.history.settings.ctrl_tab_switches_tab
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab))
                && !self.sessions.sessions.is_empty()
            {
                let len = self.sessions.sessions.len();
                self.sessions.active_tab = Some(match self.sessions.active_tab {
                    Some(idx) => (idx + 1) % len,
                    None => 0,
                });
            }
        }

        // Update Windows low-level keyboard hook & forward any captured keys
        if let Some(hook) = &self.win_hook {
            let active_session = self
                .sessions
                .active_tab
                .and_then(|idx| self.sessions.sessions.get(idx));
            let hook_active = !modal_open
                && active_session
                    .is_some_and(|s| s.status == ConnectionStatus::Connected && !s.view_only);
            let grab_override = active_session.is_some_and(|s| s.keyboard_grab);
            hook.set_state(
                hook_active,
                self.history.settings.capture_win_key || grab_override,
                self.history.settings.capture_system_shortcuts || grab_override,
            );
            if let Some(s) = active_session {
                for (keysym, down) in hook.drain_events() {
                    s.send_key(keysym, down);
                }
            } else {
                let _ = hook.drain_events();
            }
        }

        // Poll active VNC sessions & clipboard
        self.sessions
            .poll_all(&ctx, &mut self.history, &mut self.clipboard);

        // Top Tab Bar (hidden in fullscreen unless mouse is near top edge)
        let show_top_chrome = if self.is_fullscreen {
            ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < 48.0))
        } else {
            true
        };

        if show_top_chrome {
            egui::Panel::top("tab_bar_panel").show(ui, |ui| {
                match show_tab_bar(ui, &self.sessions, &self.history, self.is_fullscreen) {
                    TabBarAction::SelectHome => self.sessions.active_tab = None,
                    TabBarAction::SelectTab(idx) => self.sessions.active_tab = Some(idx),
                    TabBarAction::CloseTab(idx) => {
                        if let Some(s) = self.sessions.sessions.get(idx) {
                            self.home.invalidate_thumbnail(s.profile.id);
                        }
                        self.sessions.close_tab(idx, &self.history);
                    }
                    TabBarAction::ToggleFullscreen => self.toggle_fullscreen(&ctx),
                    TabBarAction::OpenSettings => self.settings_dialog.open = true,
                    TabBarAction::None => {}
                }

                // Session Toolbar when a VNC tab is active
                if let Some(active_idx) = self.sessions.active_tab {
                    if let Some(session) = self.sessions.sessions.get_mut(active_idx) {
                        ui.separator();
                        match show_session_toolbar(
                            ui,
                            session,
                            &mut self.history,
                            &mut self.clipboard,
                            &mut self.sticky,
                            self.is_fullscreen,
                            &mut self.status_toast,
                        ) {
                            ToolbarAction::ToggleFullscreen => self.toggle_fullscreen(&ctx),
                            ToolbarAction::Reconnect => {
                                let profile = session.profile.clone();
                                let pw = if profile.has_saved_password {
                                    vault::load_password(profile.id)
                                } else {
                                    None
                                };
                                self.sessions.close_tab(active_idx, &self.history);
                                self.sessions.open_session(profile, pw);
                            }
                            ToolbarAction::None => {}
                        }
                    }
                }
            });
        }

        // Optional toast bar at bottom
        if let Some(msg) = self.status_toast.clone() {
            egui::Panel::bottom("toast_panel").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(&msg);
                    if ui.small_button("Dismiss").clicked() {
                        self.status_toast = None;
                    }
                });
            });
        }

        // Main Central Panel: either Home Launcher or Active VNC Canvas
        let margin = if self.sessions.active_tab.is_some() { 0.0 } else { 12.0 };
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(ui.style()).inner_margin(margin))
            .show(ui, |ui| {
                if let Some(active_idx) = self.sessions.active_tab {
                    if let Some(session) = self.sessions.sessions.get_mut(active_idx) {
                        show_viewer_canvas(
                            ui,
                            session,
                            self.history.settings.show_hud_overlay,
                            !modal_open,
                        );
                    }
                } else {
                    match self.home.show(ui, &mut self.history) {
                        HomeAction::Connect { profile, password } => {
                            self.sessions.open_session(profile, password);
                        }
                        HomeAction::EditProfile(profile) => {
                            self.edit_dialog = Some(EditProfileDialog::from_profile(profile));
                        }
                        HomeAction::None => {}
                    }
                }
            });

        // Modals
        if let Some(active_idx) = self.sessions.active_tab {
            if let Some(session) = self.sessions.sessions.get_mut(active_idx) {
                if show_password_prompt_dialog(&ctx, session, &mut self.history) {
                    self.sessions.close_tab(active_idx, &self.history);
                }
            }
        }
        if let Some(mut dialog) = self.edit_dialog.take() {
            if dialog.show(&ctx, &mut self.history).is_none() {
                self.edit_dialog = Some(dialog);
            }
        }
        self.settings_dialog.show(
            &ctx,
            &mut self.history,
            &mut self.clipboard,
            &mut self.status_toast,
            self.win_hook.as_ref().map(|h| h.captured_count()),
        );
    }

    fn on_exit(&mut self) {
        // Save thumbnails for any still-open tabs on app close
        let indices: Vec<usize> = (0..self.sessions.sessions.len()).rev().collect();
        for idx in indices {
            self.sessions.close_tab(idx, &self.history);
        }
        let _ = self.history.save();
    }
}
