use crate::config::history::HistoryStore;
use crate::session::manager::{ConnectionStatus, SessionManager};
use eframe::egui;

/// Actions triggered by clicking the tab bar.
pub enum TabBarAction {
    None,
    SelectHome,
    SelectTab(usize),
    CloseTab(usize),
    ToggleFullscreen,
    OpenSettings,
}

/// Renders the top multi-session tab bar.
pub fn show_tab_bar(
    ui: &mut egui::Ui,
    sessions: &SessionManager,
    _history: &HistoryStore,
    is_fullscreen: bool,
) -> TabBarAction {
    let mut action = TabBarAction::None;

    ui.horizontal(|ui| {
        // Home / Launcher tab
        let home_selected = sessions.active_tab.is_none();
        if ui
            .selectable_label(home_selected, "🏠 Connections")
            .clicked()
        {
            action = TabBarAction::SelectHome;
        }

        ui.separator();

        for (idx, session) in sessions.sessions.iter().enumerate() {
            let is_active = sessions.active_tab == Some(idx);
            let status_color = match &session.status {
                ConnectionStatus::Connecting | ConnectionStatus::Reconnecting { .. } => {
                    egui::Color32::from_rgb(240, 180, 40)
                }
                ConnectionStatus::Connected => egui::Color32::from_rgb(60, 200, 100),
                ConnectionStatus::Error(_) | ConnectionStatus::Disconnected => {
                    egui::Color32::from_rgb(220, 70, 70)
                }
            };

            ui.group(|ui| {
                ui.horizontal(|ui| {
                    let (dot_rect, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 4.0, status_color);

                    let base = session.profile.display_name();
                    let title = match session
                        .profile
                        .remote_name
                        .as_deref()
                        .filter(|n| !n.trim().is_empty() && !n.eq_ignore_ascii_case(&base))
                    {
                        Some(pc_name) => format!("{base} ({pc_name})"),
                        None => base,
                    };
                    let resp = ui.selectable_label(is_active, title);
                    if resp.clicked() {
                        action = TabBarAction::SelectTab(idx);
                    }
                    if resp.middle_clicked() {
                        action = TabBarAction::CloseTab(idx);
                    }

                    if ui.small_button("×").on_hover_text("Close tab").clicked() {
                        action = TabBarAction::CloseTab(idx);
                    }
                });
            });
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("⚙")
                .on_hover_text("Global Settings")
                .clicked()
            {
                action = TabBarAction::OpenSettings;
            }
            let fs_label = if is_fullscreen { "Exit Fullscreen (F11)" } else { "Fullscreen (F11)" };
            if ui.button(if is_fullscreen { "🗗" } else { "⛶" }).on_hover_text(fs_label).clicked() {
                action = TabBarAction::ToggleFullscreen;
            }
        });
    });

    action
}
