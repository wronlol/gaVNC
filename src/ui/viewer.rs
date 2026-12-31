use crate::config::profile::ScalingMode;
use crate::input::keymap::{egui_key_to_keysym, XK_ALT_L, XK_CONTROL_L, XK_SHIFT_L};
use crate::session::manager::{ConnectionStatus, VncSession};
use eframe::egui;

/// Renders the active VNC framebuffer canvas and forwards mouse/keyboard input.
pub fn show_viewer_canvas(
    ui: &mut egui::Ui,
    session: &mut VncSession,
    show_hud: bool,
    allow_focus: bool,
) {
    match &session.status {
        ConnectionStatus::Connecting => {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.add_space(8.0);
                    ui.heading(format!("Connecting to {}...", session.profile.address()));
                });
            });
            return;
        }
        ConnectionStatus::Reconnecting {
            attempt,
            max_attempts,
            delay_secs,
        } => {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.add_space(8.0);
                    ui.heading(format!("Connection lost to {}", session.profile.address()));
                    ui.add_space(4.0);
                    ui.label(format!(
                        "Reconnecting (attempt {attempt}/{max_attempts}, retrying in {delay_secs}s)..."
                    ));
                });
            });
            return;
        }
        ConnectionStatus::Error(err) => {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, format!("Connection Error: {err}"));
                });
            });
            return;
        }
        ConnectionStatus::Disconnected => {
            ui.centered_and_justified(|ui| {
                ui.heading("Disconnected from remote host.");
            });
            return;
        }
        ConnectionStatus::Connected => {}
    }

    let fb_w = session.fb_width as f32;
    let fb_h = session.fb_height as f32;
    if fb_w <= 0.0 || fb_h <= 0.0 {
        ui.centered_and_justified(|ui| {
            ui.spinner();
        });
        return;
    }

    let ctx = ui.ctx().clone();
    let Some(tex) = session.ensure_texture(&ctx) else {
        return;
    };
    let tex_id = tex.id();

    let render_canvas = |ui: &mut egui::Ui, target_size: egui::Vec2| {
        let (rect, response) =
            ui.allocate_exact_size(target_size, egui::Sense::click_and_drag());

        ui.painter().image(
            tex_id,
            rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );

        // Request keyboard focus when clicked, grabbed+hovered, or when no other widget owns focus
        if allow_focus
            && (response.clicked()
                || (session.keyboard_grab && response.hovered())
                || ui.memory(|m| m.focused().is_none()))
        {
            response.request_focus();
        }

        // Keep Tab, Arrow keys, and Escape locked to the canvas instead of moving egui UI focus
        if allow_focus && response.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                );
            });
        }

        // Pointer input translation
        if !session.view_only {
            if let Some(pos) = response.hover_pos() {
                if rect.contains(pos) {
                    let nx = ((pos.x - rect.min.x) / rect.width()).clamp(0.0, 1.0);
                    let ny = ((pos.y - rect.min.y) / rect.height()).clamp(0.0, 1.0);
                    let rx = (nx * fb_w).round().min(fb_w - 1.0) as u16;
                    let ry = (ny * fb_h).round().min(fb_h - 1.0) as u16;

                    let ptr = ui.input(|i| i.pointer.clone());
                    let mut mask = 0u8;
                    if ptr.primary_down() {
                        mask |= 1 << 0;
                    }
                    if ptr.middle_down() {
                        mask |= 1 << 1;
                    }
                    if ptr.secondary_down() {
                        mask |= 1 << 2;
                    }
                    session.send_pointer(rx, ry, mask);

                    // Use unsmoothed raw MouseWheel events instead of smooth_scroll_delta,
                    // which decays across multiple frames and causes one notch to send ~6 clicks.
                    let wheel_events: Vec<f32> = ui.input(|i| {
                        i.events
                            .iter()
                            .filter_map(|ev| match ev {
                                egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => {
                                    Some(delta.y)
                                }
                                _ => None,
                            })
                            .collect()
                    });
                    for dy in wheel_events {
                        let bit = if dy > 0.0 { 1 << 3 } else { 1 << 4 };
                        session.send_pointer(rx, ry, mask | bit);
                        session.send_pointer(rx, ry, mask);
                    }
                }
            }

            // Keyboard input translation when canvas has focus
            if allow_focus && (response.has_focus() || session.keyboard_grab) {
                let events = ui.input(|i| i.events.clone());
                for ev in events {
                    match ev {
                        egui::Event::Copy => {
                            session.send_key(XK_CONTROL_L, true);
                            session.send_key(b'c' as u32, true);
                            session.send_key(b'c' as u32, false);
                            session.send_key(XK_CONTROL_L, false);
                        }
                        egui::Event::Cut => {
                            session.send_key(XK_CONTROL_L, true);
                            session.send_key(b'x' as u32, true);
                            session.send_key(b'x' as u32, false);
                            session.send_key(XK_CONTROL_L, false);
                        }
                        egui::Event::Paste(_) | egui::Event::PasteImage(_) => {
                            session.send_key(XK_CONTROL_L, true);
                            session.send_key(b'v' as u32, true);
                            session.send_key(b'v' as u32, false);
                            session.send_key(XK_CONTROL_L, false);
                        }
                        egui::Event::Key {
                            key,
                            pressed,
                            modifiers,
                            ..
                        } => {
                            if let Some(ks) = egui_key_to_keysym(key, modifiers.shift) {
                                if modifiers.ctrl && pressed {
                                    session.send_key(XK_CONTROL_L, true);
                                }
                                if modifiers.alt && pressed {
                                    session.send_key(XK_ALT_L, true);
                                }
                                if modifiers.shift && pressed {
                                    session.send_key(XK_SHIFT_L, true);
                                }
                                session.send_key(ks, pressed);
                                if !pressed {
                                    if modifiers.ctrl {
                                        session.send_key(XK_CONTROL_L, false);
                                    }
                                    if modifiers.alt {
                                        session.send_key(XK_ALT_L, false);
                                    }
                                    if modifiers.shift {
                                        session.send_key(XK_SHIFT_L, false);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        // Optional HUD overlay in top-right corner
        if show_hud {
            let hud_pos = rect.right_top() + egui::vec2(-12.0, 12.0);
            let hud_text = format!(
                "{}x{} | {:.1} FPS | {:.0} kbps",
                session.fb_width, session.fb_height, session.stats.fps, session.stats.kbps
            );
            ui.painter().text(
                hud_pos,
                egui::Align2::RIGHT_TOP,
                hud_text,
                egui::FontId::monospace(12.0),
                egui::Color32::from_rgb(120, 255, 160),
            );
        }
    };

    match session.scaling {
        ScalingMode::FitToWindow => {
            let avail = ui.available_size();
            let scale = (avail.x / fb_w).min(avail.y / fb_h).max(0.05);
            let target = egui::vec2(fb_w * scale, fb_h * scale);
            ui.centered_and_justified(|ui| {
                render_canvas(ui, target);
            });
        }
        ScalingMode::Stretch => {
            let avail = ui.available_size();
            render_canvas(ui, avail);
        }
        ScalingMode::Native1to1 => {
            egui::ScrollArea::both().show(ui, |ui| {
                render_canvas(ui, egui::vec2(fb_w, fb_h));
            });
        }
    }
}
