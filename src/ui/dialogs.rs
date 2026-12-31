use crate::clipboard::ClipboardBridge;
use crate::config::app_data_dir;
use crate::config::history::HistoryStore;
use crate::config::profile::{ConnectionProfile, QualityPreset, ScalingMode};
use crate::config::vault;
use crate::session::manager::VncSession;
use eframe::egui;

/// State for the Edit Profile / Alias modal dialog.
pub struct EditProfileDialog {
    pub profile: ConnectionProfile,
    pub tags_text: String,
    pub new_password: String,
}

impl EditProfileDialog {
    pub fn from_profile(profile: ConnectionProfile) -> Self {
        let tags_text = profile.tags.join(", ");
        Self {
            profile,
            tags_text,
            new_password: String::new(),
        }
    }

    /// Renders the modal; returns `Some(true)` if saved, `Some(false)` if cancelled.
    pub fn show(&mut self, ctx: &egui::Context, history: &mut HistoryStore) -> Option<bool> {
        let mut result = None;
        egui::Window::new("Edit Connection Profile")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                egui::Grid::new("edit_profile_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Alias:");
                        ui.text_edit_singleline(&mut self.profile.alias);
                        ui.end_row();

                        ui.label("Host:");
                        ui.text_edit_singleline(&mut self.profile.host);
                        ui.end_row();

                        ui.label("Port:");
                        ui.add(egui::DragValue::new(&mut self.profile.port).range(1..=65535));
                        ui.end_row();

                        ui.label("Tags (comma-sep):");
                        ui.text_edit_singleline(&mut self.tags_text);
                        ui.end_row();

                        ui.label("Scaling:");
                        egui::ComboBox::from_id_salt("edit_scaling")
                            .selected_text(self.profile.scaling.label())
                            .show_ui(ui, |ui| {
                                for m in [
                                    ScalingMode::FitToWindow,
                                    ScalingMode::Native1to1,
                                    ScalingMode::Stretch,
                                ] {
                                    ui.selectable_value(&mut self.profile.scaling, m, m.label());
                                }
                            });
                        ui.end_row();

                        ui.label("Quality:");
                        egui::ComboBox::from_id_salt("edit_quality")
                            .selected_text(self.profile.quality.label())
                            .show_ui(ui, |ui| {
                                for q in [
                                    QualityPreset::Auto,
                                    QualityPreset::Lossless,
                                    QualityPreset::Balanced,
                                    QualityPreset::LowBandwidth,
                                ] {
                                    ui.selectable_value(&mut self.profile.quality, q, q.label());
                                }
                            });
                        ui.end_row();

                        ui.label("Update Password:");
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_password)
                                .password(true)
                                .hint_text("(leave blank to keep existing)"),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                ui.checkbox(&mut self.profile.view_only, "View-Only by default");
                ui.checkbox(&mut self.profile.remember_password, "Remember password in Windows Vault");

                let mut save_thumb = self
                    .profile
                    .save_thumbnail
                    .unwrap_or(history.settings.save_thumbnails_by_default);
                if ui.checkbox(&mut save_thumb, "Save last-screen preview").changed() {
                    self.profile.save_thumbnail = Some(save_thumb);
                }

                if self.profile.has_saved_password && ui.button("Clear Saved Password").clicked() {
                    vault::delete_password(self.profile.id);
                    self.profile.has_saved_password = false;
                }

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        self.profile.tags = self
                            .tags_text
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        if !self.new_password.is_empty() && self.profile.remember_password {
                            if vault::save_password(self.profile.id, &self.new_password).is_ok() {
                                self.profile.has_saved_password = true;
                            }
                        }
                        history.upsert_profile(self.profile.clone());
                        result = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        result = Some(false);
                    }
                });
            });
        result
    }
}

/// Active tab inside the Settings modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    About,
}

/// Persistent state for the Settings & About modal.
#[derive(Default)]
pub struct SettingsDialogState {
    pub open: bool,
    pub tab: SettingsTab,
    about_icon: Option<egui::TextureHandle>,
}

impl SettingsDialogState {
    fn ensure_about_icon(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if self.about_icon.is_none() {
            if let Ok(img) = image::load_from_memory(include_bytes!("../../assets/icon.png")) {
                let rgba = img.to_rgba8();
                let color_img = egui::ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                self.about_icon = Some(ctx.load_texture(
                    "about_app_icon",
                    color_img,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        self.about_icon.as_ref().map(|t| t.id())
    }

    /// Renders the tabbed Global Settings & About modal.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        history: &mut HistoryStore,
        clipboard: &mut ClipboardBridge,
        status_toast: &mut Option<String>,
        hook_diag: Option<crate::input::win_hook::HookDiagnostics>,
    ) {
        if !self.open {
            return;
        }
        let mut still_open = self.open;
        let icon_id = self.ensure_about_icon(ctx);

        egui::Window::new("Settings")
            .open(&mut still_open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, SettingsTab::General, "⚙ General");
                    ui.selectable_value(&mut self.tab, SettingsTab::About, "ℹ About");
                });
                ui.separator();

                match self.tab {
                    SettingsTab::General => {
                        let mut changed = false;
                        changed |= ui
                            .checkbox(
                                &mut history.settings.save_thumbnails_by_default,
                                "Save last-screen preview thumbnails by default",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut history.settings.clipboard_sync_enabled,
                                "Enable bidirectional clipboard sharing",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut history.settings.send_clipboard_on_connect,
                                "Send host clipboard to remote on connect",
                            )
                            .on_hover_text(
                                "Automatically copies your current local clipboard to the remote PC as soon as a session connects",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut history.settings.ctrl_w_closes_tab,
                                "Ctrl+W closes active tab",
                            )
                            .on_hover_text(
                                "When disabled, Ctrl+W is forwarded to the remote host instead of closing the tab",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut history.settings.ctrl_tab_switches_tab,
                                "Ctrl+Tab switches to next tab",
                            )
                            .on_hover_text(
                                "When disabled, Ctrl+Tab is forwarded to the remote host instead of switching tabs",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut history.settings.f11_toggles_fullscreen,
                                "F11 toggles fullscreen",
                            )
                            .on_hover_text(
                                "When disabled (default), F11 is forwarded to the remote host instead of toggling fullscreen",
                            )
                            .changed();
                        ui.separator();
                        ui.label(egui::RichText::new("Windows Key Capture").strong());
                        changed |= ui
                            .checkbox(
                                &mut history.settings.capture_win_key,
                                "Capture Windows key",
                            )
                            .on_hover_text(
                                "Sends the Windows key to the remote host instead of opening your local Start menu while a session is active",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(
                                &mut history.settings.capture_system_shortcuts,
                                "Capture Alt+Tab, Alt+F4 and system shortcuts",
                            )
                            .on_hover_text(
                                "Opt-in low-level hook that captures Alt+Tab, Alt+F4, Alt+Esc, and Ctrl+Esc while a VNC session is active",
                            )
                            .changed();
                        if let Some(d) = hook_diag {
                            let color = if d.alive {
                                egui::Color32::from_rgb(90, 210, 120)
                            } else {
                                egui::Color32::LIGHT_RED
                            };
                            ui.colored_label(
                                color,
                                egui::RichText::new(format!(
                                    "Hook: {} | seen:{} act:{} fg:{} cap:{} vk:0x{:02X}",
                                    if d.alive { "Alive" } else { "Stopped" },
                                    d.seen,
                                    d.active,
                                    d.fg_match,
                                    d.captured,
                                    d.last_vk
                                ))
                                .monospace()
                                .small(),
                            );
                        } else {
                            ui.colored_label(
                                egui::Color32::LIGHT_RED,
                                egui::RichText::new("Windows keyboard hook: Failed to install").small(),
                            );
                        }
                        changed |= ui
                            .checkbox(
                                &mut history.settings.show_hud_overlay,
                                "Show FPS / bandwidth HUD overlay",
                            )
                            .changed();
                        changed |= ui
                            .checkbox(&mut history.settings.dark_mode, "Dark mode")
                            .changed();

                        if changed {
                            let _ = history.save();
                        }
                    }
                    SettingsTab::About => {
                        let version = env!("CARGO_PKG_VERSION");
                        let build_mode = if cfg!(debug_assertions) {
                            "Debug"
                        } else {
                            "Release"
                        };
                        let data_dir = app_data_dir();

                        ui.horizontal(|ui| {
                            if let Some(tex_id) = icon_id {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(64.0, 64.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().image(
                                    tex_id,
                                    rect,
                                    egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    ),
                                    egui::Color32::WHITE,
                                );
                            }
                            ui.vertical(|ui| {
                                ui.heading("gaVNC");
                                ui.label(format!("Version {version} ({build_mode}, Windows x86_64)"));
                                ui.label(
                                    egui::RichText::new("Fast tabbed VNC Viewer for Windows")
                                        .small()
                                        .weak(),
                                );
                            });
                        });

                        ui.add_space(8.0);
                        ui.separator();

                        egui::Grid::new("about_info_grid")
                            .num_columns(2)
                            .spacing([12.0, 6.0])
                            .show(ui, |ui| {
                                ui.strong("Author:");
                                ui.label("Łukasz Gawron");
                                ui.end_row();

                                ui.strong("License:");
                                ui.label("MIT License (© 2026 Łukasz Gawron)");
                                ui.end_row();

                                ui.strong("Built with:");
                                ui.label("Rust, eframe / egui, tokio, vnc-rs, keyring");
                                ui.end_row();

                                ui.strong("Data Folder:");
                                ui.label(
                                    egui::RichText::new(data_dir.display().to_string())
                                        .monospace()
                                        .small(),
                                );
                                ui.end_row();
                            });

                        ui.add_space(8.0);
                        ui.separator();
                        ui.strong("Shortcuts:");
                        ui.label(
                            egui::RichText::new(
                                "F11: Toggle Fullscreen (opt-in)  •  Ctrl+W: Close tab  •  Ctrl+Tab: Next tab\nMiddle-click tab: Close  •  Grab Keys: Capture Alt+Tab / Win",
                            )
                            .small()
                            .weak(),
                        );

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("📂 Open Data Folder").clicked() {
                                let _ = std::fs::create_dir_all(&data_dir);
                                let _ = std::process::Command::new("explorer")
                                    .arg(&data_dir)
                                    .spawn();
                            }
                            if ui.button("📋 Copy Version Info").clicked() {
                                let info = format!(
                                    "gaVNC v{version} ({build_mode}, Windows x86_64)\nAuthor: Łukasz Gawron\nLicense: MIT\nData: {}",
                                    data_dir.display()
                                );
                                clipboard.apply_remote_text(&info);
                                *status_toast = Some("Copied version info to clipboard".into());
                            }
                        });
                    }
                }
            });
        self.open = still_open;
    }
}

/// Renders an interactive password prompt when a VNC server requests VNCAuth and no password was saved.
/// Returns `true` if the user cancelled and the tab should be closed.
pub fn show_password_prompt_dialog(
    ctx: &egui::Context,
    session: &mut VncSession,
    history: &mut HistoryStore,
) -> bool {
    let Some(mut auth) = session.pending_auth.take() else {
        return false;
    };

    let mut submit = false;
    let mut cancel = false;

    egui::Window::new(format!("Password Required — {}", session.profile.display_name()))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!(
                "The VNC server at {} requires a password.",
                session.profile.address()
            ));
            if let Some(err) = &auth.error_message {
                ui.add_space(4.0);
                ui.colored_label(egui::Color32::LIGHT_RED, err);
            }
            ui.add_space(6.0);

            let resp = ui.add(
                egui::TextEdit::singleline(&mut auth.password_input)
                    .password(true)
                    .desired_width(260.0)
                    .hint_text("Enter VNC password"),
            );
            if !auth.focused_once {
                resp.request_focus();
                auth.focused_once = true;
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                cancel = true;
            }

            ui.add_space(4.0);
            ui.checkbox(&mut auth.remember, "Remember password in Windows Credential Manager");
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                if ui.button("Connect").clicked() {
                    submit = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });

    if submit {
        session.profile.remember_password = auth.remember;
        if auth.remember && !auth.password_input.is_empty() {
            if vault::save_password(session.profile.id, &auth.password_input).is_ok() {
                session.profile.has_saved_password = true;
            }
        }
        history.upsert_profile(session.profile.clone());
        let _ = auth.reply_tx.send(Some(auth.password_input));
        false
    } else if cancel {
        let _ = auth.reply_tx.send(None);
        true
    } else {
        session.pending_auth = Some(auth);
        false
    }
}
