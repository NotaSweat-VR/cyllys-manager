//! Details: a flat, sortable list of every process with all the numbers.

use eframe::egui::{self, Pos2, Rect, Sense, Vec2};

use super::{cell_text, col, header, matches, row_bg, Col, ROW_H};
use crate::app::{App, Selection, SortCol, Target};
use crate::collector::Proc;
use crate::theme;
use crate::widgets;

const COLS: [Col; 12] = [
    col("Name", 210.0, SortCol::Name, false),
    col("PID", 66.0, SortCol::Pid, true),
    col("Status", 90.0, SortCol::Status, false),
    col("CPU", 66.0, SortCol::Cpu, true),
    col("Memory", 92.0, SortCol::Mem, true),
    col("Working set", 96.0, SortCol::WorkingSet, true),
    col("Threads", 70.0, SortCol::Threads, true),
    col("Handles", 74.0, SortCol::Handles, true),
    col("Priority", 104.0, SortCol::Priority, false),
    col("Session", 66.0, SortCol::Session, true),
    col("Running", 80.0, SortCol::Age, true),
    col("Path", 0.0, SortCol::Path, false),
];

impl App {
    pub(crate) fn page_details(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let p = self.palette;
        let services_by_pid = {
            let mut m: std::collections::HashMap<u32, Vec<&str>> = std::collections::HashMap::new();
            for s in snap.services.iter().filter(|s| s.pid != 0) {
                m.entry(s.pid).or_default().push(&s.name);
            }
            m
        };
        let mut rows: Vec<&Proc> = snap
            .procs
            .iter()
            .filter(|pr| {
                let svc = services_by_pid.get(&pr.pid).map(|v| v.join(" ")).unwrap_or_default();
                matches(&self.search, &[&pr.name, &pr.desc, &pr.pid.to_string(), pr.exe.as_deref().unwrap_or(""), &svc])
            })
            .collect();
        let (c, desc) = self.details_sort;
        rows.sort_by(|a, b| {
            let o = match c {
                SortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortCol::Pid => a.pid.cmp(&b.pid),
                SortCol::Status => a.suspended.cmp(&b.suspended),
                SortCol::Cpu => a.cpu.total_cmp(&b.cpu),
                SortCol::Mem => a.mem.cmp(&b.mem),
                SortCol::WorkingSet => a.working_set.cmp(&b.working_set),
                SortCol::Threads => a.threads.cmp(&b.threads),
                SortCol::Handles => a.handles.cmp(&b.handles),
                SortCol::Priority => (a.priority as u8).cmp(&(b.priority as u8)),
                SortCol::Session => a.session.cmp(&b.session),
                SortCol::Age => a.age_secs.cmp(&b.age_secs),
                SortCol::Path => a.exe.cmp(&b.exe),
                _ => a.cpu.total_cmp(&b.cpu),
            };
            let o = if desc { o.reverse() } else { o };
            o.then(a.pid.cmp(&b.pid))
        });
        let frozen = self.list_frozen(ui) && self.rank_details_sort == Some(self.details_sort);
        if frozen {
            rows.sort_by_key(|r| self.rank_details.get(&r.pid).copied().unwrap_or(usize::MAX));
        } else {
            self.rank_details = rows.iter().enumerate().map(|(i, r)| (r.pid, i)).collect();
            self.rank_details_sort = Some(self.details_sort);
        }

        ui.horizontal(|ui| {
            widgets::section_title(ui, "Details", &format!("{} processes", rows.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let target = self.selected_target();
                if widgets::pill_button(ui, "End task", theme::DANGER, true, target.is_some()).clicked() {
                    if let Some(t) = target {
                        self.request_end(t.pids.clone(), t.desc.to_string(), std::slice::from_ref(&t.name));
                    }
                }
            });
        });
        ui.add_space(6.0);
        let xs = header(ui, &COLS, &mut self.details_sort, None, p.accent2);

        let scroll_index = if self.scroll_to_selected {
            self.scroll_to_selected = false;
            match &self.selected {
                Some(Selection::Pid(pid, _)) => rows.iter().position(|r| r.pid == *pid),
                _ => None,
            }
        } else {
            None
        };

        let mut new_sel = None;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(i) = scroll_index {
                area = area.vertical_scroll_offset(((i as f32) * (ROW_H + 2.0) - 120.0).max(0.0));
            }
            area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for pr in &rows[range] {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
                    let painter = ui.painter();
                    let cell = |i: usize| {
                        let (x, w) = xs[i];
                        Rect::from_min_size(Pos2::new(rect.left() + x, rect.top()), Vec2::new(w, ROW_H))
                    };
                    let selected = self.selected == Some(Selection::Pid(pr.pid, pr.created));
                    row_bg(painter, rect, resp.hovered(), selected, p.accent);
                    let n = cell(0);
                    let icon = Rect::from_center_size(Pos2::new(n.left() + 16.0, rect.center().y), Vec2::splat(16.0));
                    widgets::process_icon(painter, icon, self.icon(&pr.exe), &pr.name);
                    cell_text(painter, Rect::from_min_max(Pos2::new(icon.right() + 2.0, n.top()), n.right_bottom()), &pr.name, theme::font(13.0), theme::TEXT, false);
                    cell_text(painter, cell(1), &pr.pid.to_string(), theme::font(12.5), theme::TEXT_DIM, true);
                    let (st, sc) = if pr.suspended { ("Suspended", theme::WARN) } else { ("Running", theme::TEXT_DIM) };
                    cell_text(painter, cell(2), st, theme::font(12.5), sc, false);
                    widgets::heat(painter, cell(3), pr.cpu / 50.0, theme::CPU);
                    cell_text(painter, cell(3), &format!("{:.1}", pr.cpu), theme::font(12.5), theme::TEXT, true);
                    cell_text(painter, cell(4), &widgets::bytes(pr.mem), theme::font(12.5), theme::TEXT, true);
                    cell_text(painter, cell(5), &widgets::bytes(pr.working_set), theme::font(12.5), theme::TEXT_DIM, true);
                    cell_text(painter, cell(6), &pr.threads.to_string(), theme::font(12.5), theme::TEXT_DIM, true);
                    cell_text(painter, cell(7), &pr.handles.to_string(), theme::font(12.5), theme::TEXT_DIM, true);
                    cell_text(painter, cell(8), pr.priority.label(), theme::font(12.5), theme::TEXT_DIM, false);
                    cell_text(painter, cell(9), &pr.session.to_string(), theme::font(12.5), theme::TEXT_DIM, true);
                    cell_text(painter, cell(10), &widgets::short_age(pr.age_secs), theme::font(12.5), theme::TEXT_DIM, true);
                    cell_text(painter, cell(11), pr.exe.as_deref().unwrap_or(""), theme::font(12.0), theme::TEXT_FAINT, false);
                    if resp.clicked() || resp.secondary_clicked() {
                        new_sel = Some(Selection::Pid(pr.pid, pr.created));
                    }
                    let mut tip = pr.desc.to_string();
                    if let Some(svcs) = services_by_pid.get(&pr.pid) {
                        tip.push_str(&format!("\nServices: {}", svcs.join(", ")));
                    }
                    let target = Target::single(pr);
                    resp.on_hover_text_at_pointer(tip).context_menu(|ui| self.process_menu(ui, &target));
                }
            });
        });
        if let Some(s) = new_sel {
            self.selected = Some(s);
        }
    }
}
