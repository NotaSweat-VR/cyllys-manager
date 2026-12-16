//! Services: every Windows service with start / stop / restart.

use eframe::egui::{self, Align2, Pos2, Rect, Sense, Vec2};

use super::{cell_text, col, header, matches, row_bg, Col, ROW_H};
use crate::app::{App, Page, Selection, SortCol};
use crate::theme::{self, alpha};
use crate::widgets;
use crate::win;

const COLS: [Col; 5] = [
    col("Name", 220.0, SortCol::Name, false),
    col("PID", 70.0, SortCol::Pid, true),
    col("Description", 0.0, SortCol::Path, false),
    col("Status", 120.0, SortCol::Status, false),
    col("Startup type", 120.0, SortCol::StartType, false),
];

impl App {
    pub(crate) fn page_services(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let p = self.palette;
        let mut list: Vec<_> = snap.services.iter().filter(|s| matches(&self.search, &[&s.name, &s.display, &s.pid.to_string()])).collect();
        let (c, desc) = self.services_sort;
        list.sort_by(|a, b| {
            let o = match c {
                SortCol::Pid => a.pid.cmp(&b.pid),
                SortCol::Path => a.display.to_lowercase().cmp(&b.display.to_lowercase()),
                SortCol::Status => a.state.cmp(&b.state),
                SortCol::StartType => a.start_type.cmp(&b.start_type),
                _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            };
            if desc { o.reverse() } else { o }
        });
        let running = snap.services.iter().filter(|s| s.state == 4).count();

        ui.horizontal(|ui| {
            widgets::section_title(ui, "Services", &format!("{} running · {} total", running, snap.services.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::pill_button(ui, "Open Services app", p.accent, false, true).clicked() {
                    let _ = win::shell_open("services.msc", None, "open");
                }
            });
        });
        ui.add_space(6.0);
        if !snap.services_loaded {
            ui.label(egui::RichText::new("Loading…").color(theme::TEXT_DIM));
            return;
        }
        let xs = header(ui, &COLS, &mut self.services_sort, None, p.accent2);

        let mut action: Option<(String, u8)> = None;
        let mut goto: Option<u32> = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW_H, list.len(), |ui, range| {
                for s in &list[range] {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
                    let painter = ui.painter();
                    let cell = |i: usize| {
                        let (x, w) = xs[i];
                        Rect::from_min_size(Pos2::new(rect.left() + x, rect.top()), Vec2::new(w, ROW_H))
                    };
                    row_bg(painter, rect, resp.hovered(), false, p.accent);
                    cell_text(painter, cell(0), &s.name, theme::font(13.0), theme::TEXT, false);
                    if s.pid != 0 {
                        cell_text(painter, cell(1), &s.pid.to_string(), theme::font(12.5), theme::TEXT_DIM, true);
                    }
                    cell_text(painter, cell(2), &s.display, theme::font(12.5), theme::TEXT_DIM, false);
                    let sc = match s.state {
                        4 => theme::GOOD,
                        1 => theme::TEXT_FAINT,
                        _ => theme::WARN,
                    };
                    let st = cell(3);
                    let pill = Rect::from_min_size(Pos2::new(st.left() + 6.0, st.center().y - 10.0), Vec2::new(st.width() - 20.0, 20.0));
                    painter.rect_filled(pill, egui::CornerRadius::same(10), alpha(sc, 0.16));
                    painter.text(pill.center(), Align2::CENTER_CENTER, s.state_label(), theme::font(11.5), sc);
                    cell_text(painter, cell(4), s.start_label(), theme::font(12.5), theme::TEXT_DIM, false);

                    let name = s.name.clone();
                    let pid = s.pid;
                    let state = s.state;
                    resp.context_menu(|ui| {
                        ui.set_min_width(180.0);
                        if ui.add_enabled(state == 1, egui::Button::new("▶  Start")).clicked() {
                            action = Some((name.clone(), 0));
                            ui.close();
                        }
                        if ui.add_enabled(state == 4, egui::Button::new("■  Stop")).clicked() {
                            action = Some((name.clone(), 1));
                            ui.close();
                        }
                        if ui.add_enabled(state == 4, egui::Button::new("🔄  Restart")).clicked() {
                            action = Some((name.clone(), 2));
                            ui.close();
                        }
                        ui.separator();
                        if pid != 0 && ui.button("📄  Go to details").clicked() {
                            goto = Some(pid);
                            ui.close();
                        }
                        if ui.button("🔎  Search online").clicked() {
                            win::search_online(&format!("{} service", name));
                            ui.close();
                        }
                        if ui.button("📋  Copy name").clicked() {
                            ui.ctx().copy_text(name.clone());
                            ui.close();
                        }
                    });
                }
            });
        });

        if let Some(pid) = goto {
            self.page = Page::Details;
            self.selected = self.pid_selection(pid);
            self.scroll_to_selected = true;
        }
        if let Some((name, kind)) = action {
            match kind {
                0 => {
                    let r = win::control_service(&name, true);
                    self.report(r, &format!("Starting {}", name));
                }
                1 => {
                    let r = win::control_service(&name, false);
                    self.report(r, &format!("Stopping {}", name));
                }
                _ => {
                    // Restart: stop, then start once it has stopped (off the UI thread).
                    match win::control_service(&name, false) {
                        Ok(()) => {
                            let n = name.clone();
                            std::thread::spawn(move || {
                                for _ in 0..40 {
                                    std::thread::sleep(std::time::Duration::from_millis(250));
                                    if win::control_service(&n, true).is_ok() {
                                        break;
                                    }
                                }
                            });
                            self.toast(format!("Restarting {}", name), theme::GOOD);
                        }
                        Err(e) => self.toast(e, theme::DANGER),
                    }
                }
            }
            self.refresh_now();
        }
    }
}
