use crate::clipboard::ClipboardBridge;
use crate::config::history::HistoryStore;
use crate::config::profile::ScalingMode;
use crate::input::special_keys::{SpecialCombo, StickyModifiers};
use crate::session::manager::{ConnectionStatus, VncSession};
use crate::session::worker::SessionCommand;
use eframe::egui;

/// Actions emitted by the active session toolbar.
pub enum ToolbarAction {
    None,
    ToggleFullscreen,
    Reconnect,
}

/// Renders the in-session control toolbar (scaling, special keys, clipboard, view-only, etc.).
pub fn show_session_toolbar(
    ui: &mut egui::Ui,
    session: &mut VncSession,
    history: &mut HistoryStore,
    clipboard: &mut ClipboardBridge,
    sticky: &mut StickyModifiers,
    is_fullscreen: bool,
    status_toast: &mut Option<String>,
) -> ToolbarAction {
    let mut action = ToolbarAction::None;

    ui.horizontal_wrapped(|ui| {
        // Scaling mode selector
        egui::ComboBox::from_id_salt(("scaling_mode", session.tab_id))
            .selected_text(session.scaling.label())
            .show_ui(ui, |ui| {
                for mode in [
                    ScalingMode::FitToWindow,
                    ScalingMode::Native1to1,
                    ScalingMode::Stretch,
                ] {
                    ui.selectable_value(&mut session.scaling, mode, mode.label());
                }
            });

        // Fullscreen toggle
        if ui
            .selectable_label(is_fullscreen, "⛶ Fullscreen")
            .on_hover_text("Toggle Fullscreen (F11)")
            .clicked()
        {
            action = ToolbarAction::ToggleFullscreen;
        }

        ui.separator();

        // Special Keys dropdown
        ui.menu_button("⌨ Special Keys", |ui| {
            for combo in SpecialCombo::ALL {
                if ui.button(combo.label()).clicked() {
                    combo.send(session);
                    ui.close();
                }
            }
            ui.separator();
            ui.label("Sticky Modifiers:");
            ui.horizontal(|ui| {
                if ui.selectable_label(sticky.ctrl, "Ctrl").clicked() {
                    sticky.toggle_ctrl(session);
                }
                if ui.selectable_label(sticky.alt, "Alt").clicked() {
                    sticky.toggle_alt(session);
                }
                if ui.selectable_label(sticky.shift, "Shift").clicked() {
                    sticky.toggle_shift(session);
                }
                if ui.selectable_label(sticky.super_key, "Win").clicked() {
                    sticky.toggle_super(session);
                }
            });
            if ui.button("Release All Modifiers").clicked() {
                sticky.release_all(session);
                ui.close();
            }
        });

        // Keyboard grab toggle
        ui.checkbox(&mut session.keyboard_grab, "Grab Keys")
            .on_hover_text("Capture Tab / Alt+Tab / function keys for remote session");

        // View-only toggle
        ui.checkbox(&mut session.view_only, "View Only")
            .on_hover_text("Disable mouse & keyboard input to remote host");

        ui.separator();

        // Clipboard sync & Paste-as-Keystrokes
        if ui
            .checkbox(&mut history.settings.clipboard_sync_enabled, "Clipboard")
            .on_hover_text("Bidirectional clipboard sharing")
            .changed()
        {
            let _ = history.save();
        }

        if ui
            .button("📋 Type Clipboard")
            .on_hover_text("Paste local clipboard text as keystrokes (useful on lock screens)")
            .clicked()
        {
            if let Some(text) = clipboard.read_text() {
                let _ = session
                    .cmd_tx
                    .send(SessionCommand::PasteAsKeystrokes(text));
                *status_toast = Some("Typed clipboard as keystrokes".into());
            }
        }

        // Screenshot button
        if ui
            .button("📷 Screenshot")
            .on_hover_text("Save current remote screen to PNG")
            .clicked()
        {
            let filename = format!(
                "gaVNC_{}_{}.png",
                session.profile.host.replace(':', "_"),
                chrono::Local::now().format("%Y%m%d_%H%M%S")
            );
            let path = std::path::PathBuf::from(&filename);
            match session.save_screenshot_png(&path) {
                Ok(()) => *status_toast = Some(format!("Saved {filename}")),
                Err(e) => *status_toast = Some(format!("Screenshot failed: {e}")),
            }
        }

        // HUD stats toggle
        if ui
            .selectable_label(history.settings.show_hud_overlay, "📊 HUD")
            .on_hover_text("Show FPS & bandwidth overlay")
            .clicked()
        {
            history.settings.show_hud_overlay = !history.settings.show_hud_overlay;
            let _ = history.save();
        }

        // Reconnect button if disconnected or errored
        if matches!(
            session.status,
            ConnectionStatus::Disconnected | ConnectionStatus::Error(_)
        ) && ui.button("🔄 Reconnect").clicked()
        {
            action = ToolbarAction::Reconnect;
        }
    });

    action
}
