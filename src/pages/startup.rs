//! Startup apps: everything that launches at sign-in, with on/off switches.

use eframe::egui::{self, Align2, Pos2, Rect, Sense, Vec2};

use super::{cell_text, matches};
use crate::app::App;
use crate::collector::Cmd;
use crate::theme::{self, alpha};
use crate::widgets;
use crate::win;

impl App {
    pub(crate) fn page_startup(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let p = self.palette;
        let items = snap.startup.clone();
        let enabled = items.iter().filter(|i| i.enabled).count();
        ui.horizontal(|ui| {
            widgets::section_title(ui, "Startup apps", &format!("{} enabled · {} disabled", enabled, items.len() - enabled));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::pill_button(ui, "⟳ Refresh", p.accent, false, true).clicked() {
                    let _ = self.tx.send(Cmd::RefreshStartup);
                }
            });
        });
        ui.label(
            egui::RichText::new("Turning an app off here stops it from starting when you sign in. It isn't uninstalled.")
                .font(theme::font(12.5))
                .color(theme::TEXT_FAINT),
        );
        ui.add_space(8.0);
        if !snap.startup_loaded {
            ui.label(egui::RichText::new("Loading…").color(theme::TEXT_DIM));
            return;
        }

        let mut toggled: Option<(usize, bool)> = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (idx, item) in items.iter().enumerate() {
                if !matches(&self.search, &[&item.name, &item.command]) {
                    continue;
                }
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, 58.0), Sense::click());
                theme::card(ui.painter(), r, None);
                if resp.hovered() {
                    ui.painter().rect_filled(r, egui::CornerRadius::same(14), alpha(egui::Color32::WHITE, 0.03));
                }
                let icon = Rect::from_center_size(Pos2::new(r.left() + 28.0, r.center().y), Vec2::splat(26.0));
                let tex = item.exe.as_ref().and_then(|e| self.icons.get(e.as_str()));
                widgets::process_icon(ui.painter(), icon, tex, &item.name);
                let text_right = r.right() - 250.0;
                cell_text(ui.painter(), Rect::from_min_max(Pos2::new(icon.right() + 6.0, r.top() + 6.0), Pos2::new(text_right, r.top() + 30.0)), &item.name, theme::semibold(14.0), theme::TEXT, false);
                cell_text(ui.painter(), Rect::from_min_max(Pos2::new(icon.right() + 6.0, r.top() + 28.0), Pos2::new(text_right, r.top() + 52.0)), &item.command, theme::font(11.5), theme::TEXT_FAINT, false);
                ui.painter().text(Pos2::new(r.right() - 160.0, r.center().y), Align2::RIGHT_CENTER, item.source.label(), theme::font(12.0), theme::TEXT_DIM);

                let sw = Rect::from_center_size(Pos2::new(r.right() - 120.0, r.center().y), Vec2::new(42.0, 24.0));
                let mut on = item.enabled;
                let changed = ui.scope_builder(egui::UiBuilder::new().max_rect(sw), |ui| widgets::toggle(ui, &mut on, p.accent).changed()).inner;
                ui.painter().text(
                    Pos2::new(r.right() - 90.0, r.center().y),
                    Align2::LEFT_CENTER,
                    if item.enabled { "Enabled" } else { "Disabled" },
                    theme::font(12.5),
                    if item.enabled { theme::GOOD } else { theme::TEXT_FAINT },
                );
                if changed {
                    toggled = Some((idx, on));
                }
                let exe = item.exe.clone();
                let name = item.name.clone();
                let cmd = item.command.clone();
                resp.on_hover_text(&item.command).context_menu(|ui| {
                    if let Some(e) = &exe {
                        if ui.button("📂  Open file location").clicked() {
                            win::open_file_location(e);
                            ui.close();
                        }
                    }
                    if ui.button("🔎  Search online").clicked() {
                        win::search_online(&name);
                        ui.close();
                    }
                    if ui.button("📋  Copy command").clicked() {
                        ui.ctx().copy_text(cmd.clone());
                        ui.close();
                    }
                });
                ui.add_space(4.0);
            }
            if items.is_empty() {
                ui.label(egui::RichText::new("No startup apps found.").color(theme::TEXT_DIM));
            }
        });

        if let Some((idx, on)) = toggled {
            let item = &items[idx];
            let r = win::set_startup_enabled(item, on);
            let msg = format!("{} will {}start with Windows", item.name, if on { "" } else { "no longer " });
            self.report(r, &msg);
            let _ = self.tx.send(Cmd::RefreshStartup);
        }
    }
}
