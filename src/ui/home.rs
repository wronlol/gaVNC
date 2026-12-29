use crate::config::history::HistoryStore;
use crate::config::profile::{ConnectionProfile, SortOrder};
use crate::config::{thumbnails, vault, HistoryViewMode};
use chrono::Utc;
use eframe::egui;
use std::collections::HashMap;
use uuid::Uuid;

/// Actions emitted by the Home / Connection Launcher view.
pub enum HomeAction {
    None,
    Connect {
        profile: ConnectionProfile,
        password: Option<String>,
    },
    EditProfile(ConnectionProfile),
}

/// Holds transient UI state for the Home / Connection Launcher tab.
pub struct HomeState {
    pub address_input: String,
    pub alias_input: String,
    pub password_input: String,
    pub remember_password: bool,
    pub search_query: String,
    pub show_autocomplete: bool,
    pub selected_profile_id: Option<Uuid>,
    pub thumbnail_cache: HashMap<Uuid, Option<egui::TextureHandle>>,
}

impl Default for HomeState {
    fn default() -> Self {
        Self {
            address_input: String::new(),
            alias_input: String::new(),
            password_input: String::new(),
            remember_password: true,
            search_query: String::new(),
            show_autocomplete: false,
            selected_profile_id: None,
            thumbnail_cache: HashMap::new(),
        }
    }
}

impl HomeState {
    /// Invalidates cached thumbnail for a profile so it reloads after disconnect.
    pub fn invalidate_thumbnail(&mut self, id: Uuid) {
        self.thumbnail_cache.remove(&id);
    }

    fn get_or_load_thumbnail(
        &mut self,
        ctx: &egui::Context,
        profile_id: Uuid,
    ) -> Option<egui::TextureId> {
        let entry = self.thumbnail_cache.entry(profile_id).or_insert_with(|| {
            thumbnails::load_thumbnail_image(profile_id).map(|img| {
                ctx.load_texture(
                    format!("thumb_{profile_id}"),
                    img,
                    egui::TextureOptions::LINEAR,
                )
            })
        });
        entry.as_ref().map(|t| t.id())
    }

    fn apply_profile_to_inputs(&mut self, profile: &ConnectionProfile) {
        self.address_input = profile.address();
        self.alias_input = profile.alias.clone();
        self.remember_password = profile.remember_password;
        self.selected_profile_id = Some(profile.id);
        if profile.has_saved_password {
            if let Some(pw) = vault::load_password(profile.id) {
                self.password_input = pw;
            }
        }
        self.show_autocomplete = false;
    }

    /// Renders the Quick Connect bar, autocomplete dropdown, and sorted History grid.
    pub fn show(&mut self, ui: &mut egui::Ui, history: &mut HistoryStore) -> HomeAction {
        let mut action = HomeAction::None;
        let ctx = ui.ctx().clone();

        ui.add_space(8.0);
        ui.heading("New Connection");

        // Quick Connect Form
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label("Address:");
                let addr_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.address_input)
                        .desired_width(240.0)
                        .hint_text("host:port or alias"),
                );

                if addr_resp.changed() {
                    self.show_autocomplete = !self.address_input.trim().is_empty();
                    if let Some(matched) = history.find_by_query(&self.address_input).cloned() {
                        if self.selected_profile_id != Some(matched.id) {
                            self.selected_profile_id = Some(matched.id);
                            self.alias_input = matched.alias.clone();
                            if matched.has_saved_password && self.password_input.is_empty() {
                                if let Some(pw) = vault::load_password(matched.id) {
                                    self.password_input = pw;
                                }
                            }
                        }
                    } else {
                        self.selected_profile_id = None;
                    }
                }

                ui.label("Alias:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.alias_input)
                        .desired_width(140.0)
                        .hint_text("optional name"),
                );

                ui.label("Password:");
                let pw_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.password_input)
                        .password(true)
                        .desired_width(150.0)
                        .hint_text("VNC password"),
                );

                ui.checkbox(&mut self.remember_password, "Remember");

                let enter_pressed = (addr_resp.lost_focus() || pw_resp.lost_focus())
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));

                if ui.button("🔌 Connect").clicked() || enter_pressed {
                    if let Some(connect_action) = self.build_connect_action(history) {
                        action = connect_action;
                    }
                }
            });

            // Address Autocomplete Suggestions
            if self.show_autocomplete {
                let suggestions: Vec<ConnectionProfile> = history
                    .autocomplete(&self.address_input, 5)
                    .into_iter()
                    .cloned()
                    .collect();

                if !suggestions.is_empty() {
                    ui.separator();
                    ui.label(egui::RichText::new("Suggestions:").small().weak());
                    for s in suggestions {
                        let label = if s.alias.is_empty() {
                            s.address()
                        } else {
                            format!("{} ({})", s.alias, s.address())
                        };
                        if ui.selectable_label(false, label).clicked() {
                            self.apply_profile_to_inputs(&s);
                        }
                    }
                }
            }
        });

        ui.add_space(12.0);

        // History Search, Sort & View Mode Controls
        ui.horizontal(|ui| {
            ui.heading("Saved & Recent Connections");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // View mode toggle: Tiles vs Table
                let mut view_changed = false;
                view_changed |= ui
                    .selectable_value(
                        &mut history.settings.history_view_mode,
                        HistoryViewMode::Table,
                        "☰ Table",
                    )
                    .on_hover_text("Compact table rows")
                    .changed();
                view_changed |= ui
                    .selectable_value(
                        &mut history.settings.history_view_mode,
                        HistoryViewMode::Tiles,
                        "▦ Tiles",
                    )
                    .on_hover_text("Preview thumbnail tiles")
                    .changed();
                if view_changed {
                    let _ = history.save();
                }

                ui.separator();

                egui::ComboBox::from_id_salt("history_sort_order")
                    .selected_text(history.settings.sort_order.label())
                    .show_ui(ui, |ui| {
                        for order in SortOrder::ALL {
                            if ui
                                .selectable_value(
                                    &mut history.settings.sort_order,
                                    order,
                                    order.label(),
                                )
                                .changed()
                            {
                                let _ = history.save();
                            }
                        }
                    });
                ui.label("Sort:");

                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .desired_width(200.0)
                        .hint_text("Filter alias, host, or tag..."),
                );
            });
        });

        ui.separator();

        // Connection Cards / Table
        let cards: Vec<ConnectionProfile> = history
            .sorted_filtered(&self.search_query, history.settings.sort_order)
            .into_iter()
            .cloned()
            .collect();

        if cards.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label("No connections yet. Enter a host:port above to get started!");
            });
            return action;
        }

        let mut toggle_fav_id: Option<Uuid> = None;
        let mut delete_id: Option<Uuid> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            match history.settings.history_view_mode {
                HistoryViewMode::Tiles => {
                    ui.horizontal_wrapped(|ui| {
                        for profile in cards {
                            ui.group(|ui| {
                                ui.set_width(260.0);
                                ui.vertical(|ui| {
                                    // Thumbnail preview ("last screen shown")
                                    let thumb_size = egui::vec2(244.0, 137.0);
                                    let (rect, resp) =
                                        ui.allocate_exact_size(thumb_size, egui::Sense::click());
                                    if let Some(tex_id) = self.get_or_load_thumbnail(&ctx, profile.id) {
                                        ui.painter().image(
                                            tex_id,
                                            rect,
                                            egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            ),
                                            egui::Color32::WHITE,
                                        );
                                    } else {
                                        ui.painter().rect_filled(
                                            rect,
                                            4.0,
                                            egui::Color32::from_gray(32),
                                        );
                                        ui.painter().text(
                                            rect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            "No Preview Yet",
                                            egui::FontId::proportional(13.0),
                                            egui::Color32::GRAY,
                                        );
                                    }
                                    if resp.clicked() {
                                        action = connect_action_for(&profile);
                                    }

                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let star = if profile.is_favorite { "★" } else { "☆" };
                                        if ui.small_button(star).on_hover_text("Toggle Favorite").clicked() {
                                            toggle_fav_id = Some(profile.id);
                                        }
                                        ui.strong(profile.display_name());
                                    });

                                    ui.label(egui::RichText::new(profile.address()).small().weak());
                                    ui.label(egui::RichText::new(format_meta(&profile)).small().weak());

                                    ui.horizontal(|ui| {
                                        if ui.button("Connect").clicked() {
                                            action = connect_action_for(&profile);
                                        }
                                        if ui.button("Edit").clicked() {
                                            action = HomeAction::EditProfile(profile.clone());
                                        }
                                        if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                                            delete_id = Some(profile.id);
                                        }
                                    });
                                });
                            });
                        }
                    });
                }
                HistoryViewMode::Table => {
                    egui::Grid::new("connections_table")
                        .num_columns(8)
                        .striped(true)
                        .spacing([16.0, 6.0])
                        .min_col_width(40.0)
                        .show(ui, |ui| {
                            // Header row
                            ui.strong("");
                            ui.strong("Name / Alias");
                            ui.strong("PC Name");
                            ui.strong("IP / Address");
                            ui.strong("Last Connected");
                            ui.strong("Connects");
                            ui.strong("Resolution");
                            ui.strong("Actions");
                            ui.end_row();

                            for profile in cards {
                                let star = if profile.is_favorite { "★" } else { "☆" };
                                if ui.small_button(star).on_hover_text("Toggle Favorite").clicked() {
                                    toggle_fav_id = Some(profile.id);
                                }

                                if ui
                                    .selectable_label(false, egui::RichText::new(profile.display_name()).strong())
                                    .on_hover_text("Click to connect")
                                    .clicked()
                                {
                                    action = connect_action_for(&profile);
                                }

                                let pc_name = profile
                                    .remote_name
                                    .as_deref()
                                    .filter(|n| !n.trim().is_empty())
                                    .unwrap_or("—");
                                ui.label(pc_name);

                                ui.label(egui::RichText::new(profile.address()).monospace());
                                ui.label(format_last_connected(&profile));
                                ui.label(format!("{}x", profile.connect_count));

                                let res = profile
                                    .last_resolution
                                    .map(|(w, h)| format!("{w}x{h}"))
                                    .unwrap_or_else(|| "—".to_string());
                                ui.label(res);

                                ui.horizontal(|ui| {
                                    if ui.small_button("Connect").clicked() {
                                        action = connect_action_for(&profile);
                                    }
                                    if ui.small_button("Edit").clicked() {
                                        action = HomeAction::EditProfile(profile.clone());
                                    }
                                    if ui.small_button("🗑").on_hover_text("Delete").clicked() {
                                        delete_id = Some(profile.id);
                                    }
                                });
                                ui.end_row();
                            }
                        });
                }
            }
        });

        if let Some(id) = toggle_fav_id {
            if let Some(p) = history.profiles.iter_mut().find(|p| p.id == id) {
                p.is_favorite = !p.is_favorite;
            }
            let _ = history.save();
        }
        if let Some(id) = delete_id {
            vault::delete_password(id);
            thumbnails::delete_thumbnail(id);
            self.thumbnail_cache.remove(&id);
            history.remove(id);
        }

        action
    }

    fn build_connect_action(&mut self, history: &mut HistoryStore) -> Option<HomeAction> {
        let mut profile = if let Some(id) = self.selected_profile_id {
            history.get(id).cloned()?
        } else if let Some(existing) = history.find_by_query(&self.address_input).cloned() {
            existing
        } else {
            let (host, port) = ConnectionProfile::parse_address(&self.address_input)?;
            ConnectionProfile::new(host, port)
        };

        if !self.alias_input.trim().is_empty() {
            profile.alias = self.alias_input.trim().to_string();
        }
        profile.remember_password = self.remember_password;

        let pw = if !self.password_input.is_empty() {
            if profile.remember_password && vault::save_password(profile.id, &self.password_input).is_ok() {
                profile.has_saved_password = true;
            }
            Some(self.password_input.clone())
        } else if profile.has_saved_password {
            vault::load_password(profile.id)
        } else {
            None
        };

        let id = history.upsert_profile(profile.clone());
        profile.id = id;
        self.show_autocomplete = false;

        Some(HomeAction::Connect {
            profile,
            password: pw,
        })
    }
}

fn connect_action_for(profile: &ConnectionProfile) -> HomeAction {
    let pw = if profile.has_saved_password {
        vault::load_password(profile.id)
    } else {
        None
    };
    HomeAction::Connect {
        profile: profile.clone(),
        password: pw,
    }
}

fn format_last_connected(profile: &ConnectionProfile) -> String {
    match profile.last_connected_at {
        Some(ts) => {
            let mins = (Utc::now() - ts).num_minutes();
            if mins < 1 {
                "just now".to_string()
            } else if mins < 60 {
                format!("{mins}m ago")
            } else if mins < 60 * 24 {
                format!("{}h ago", mins / 60)
            } else {
                format!("{}d ago", mins / (60 * 24))
            }
        }
        None => "never".to_string(),
    }
}

fn format_meta(profile: &ConnectionProfile) -> String {
    let when = format_last_connected(profile);
    let res = profile
        .last_resolution
        .map(|(w, h)| format!(" • {w}x{h}"))
        .unwrap_or_default();
    format!("Last: {when} • {}x{res}", profile.connect_count)
}
