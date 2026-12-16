//! Users: one card per signed-in session with its CPU/memory share and top processes.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Vec2};

use crate::app::App;
use crate::theme::{self, alpha};
use crate::widgets;

impl App {
    pub(crate) fn page_users(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let p = self.palette;
        let sessions: Vec<_> = snap.sessions.iter().filter(|s| !s.user.is_empty()).collect();
        widgets::section_title(ui, "Users", &format!("{} signed in", sessions.len()));
        ui.add_space(8.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for s in sessions {
                let procs: Vec<_> = snap.procs.iter().filter(|pr| pr.session == s.id && pr.pid != 0).collect();
                let cpu: f32 = procs.iter().map(|pr| pr.cpu).sum::<f32>().min(100.0);
                let mem: u64 = procs.iter().map(|pr| pr.mem).sum();
                let mut top = procs.clone();
                top.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));

                let h = 96.0 + 30.0 * top.len().min(5) as f32;
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, h), Sense::hover());
                theme::card(ui.painter(), r, None);
                let painter = ui.painter();
                let avatar = Pos2::new(r.left() + 40.0, r.top() + 40.0);
                theme::glow(painter, avatar, 34.0, alpha(p.accent2, 0.5));
                painter.circle_filled(avatar, 22.0, p.accent);
                let initial = s.user.chars().next().unwrap_or('?').to_ascii_uppercase();
                painter.text(avatar, Align2::CENTER_CENTER, initial, theme::semibold(20.0), Color32::WHITE);
                painter.text(Pos2::new(r.left() + 76.0, r.top() + 28.0), Align2::LEFT_CENTER, &s.user, theme::semibold(17.0), theme::TEXT);
                let state_color = if s.state == "Active" { theme::GOOD } else { theme::TEXT_FAINT };
                painter.text(
                    Pos2::new(r.left() + 76.0, r.top() + 52.0),
                    Align2::LEFT_CENTER,
                    format!("{} · session {} · {} · {} processes", s.state, s.id, s.station, procs.len()),
                    theme::font(12.5),
                    state_color,
                );
                let rx = r.right() - 20.0;
                painter.text(Pos2::new(rx, r.top() + 28.0), Align2::RIGHT_CENTER, format!("{:.0}% CPU", cpu), theme::semibold(16.0), theme::CPU);
                painter.text(Pos2::new(rx, r.top() + 52.0), Align2::RIGHT_CENTER, format!("{} memory", widgets::bytes(mem)), theme::semibold(13.0), theme::MEM);

                let mut y = r.top() + 82.0;
                for pr in top.iter().take(5) {
                    let row = Rect::from_min_size(Pos2::new(r.left() + 20.0, y), Vec2::new(r.width() - 40.0, 28.0));
                    let icon = Rect::from_center_size(Pos2::new(row.left() + 10.0, row.center().y), Vec2::splat(16.0));
                    widgets::process_icon(painter, icon, self.icon(&pr.exe), &pr.desc);
                    painter.text(Pos2::new(icon.right() + 10.0, row.center().y), Align2::LEFT_CENTER, &*pr.desc, theme::font(13.0), theme::TEXT_DIM);
                    painter.text(Pos2::new(row.right() - 110.0, row.center().y), Align2::RIGHT_CENTER, format!("{:.1}%", pr.cpu), theme::font(12.5), theme::CPU);
                    painter.text(Pos2::new(row.right(), row.center().y), Align2::RIGHT_CENTER, widgets::bytes(pr.mem), theme::font(12.5), theme::MEM);
                    y += 30.0;
                }
                ui.add_space(8.0);
            }
        });
    }
}
