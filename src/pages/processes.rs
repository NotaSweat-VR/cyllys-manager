//! Processes page: Task Manager style grouped view with Apps / Background / Windows sections.

use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Vec2};

use super::{cell_text, col, header, matches, row_bg, Col, ROW_H};
use crate::app::{App, Selection, SortCol, Target};
use crate::collector::Proc;
use crate::theme::{self, alpha};
use crate::widgets;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Pinned,
    Apps,
    Background,
    Windows,
}

impl Section {
    fn key(self) -> &'static str {
        match self {
            Section::Pinned => "Pinned",
            Section::Apps => "Apps",
            Section::Background => "Background processes",
            Section::Windows => "Windows processes",
        }
    }
}

struct Group<'a> {
    key: String,
    name: Arc<str>,
    members: Vec<&'a Proc>,
    cpu: f32,
    mem: u64,
    disk: f64,
    gpu: f32,
}

impl<'a> Group<'a> {
    fn new(key: String, members: Vec<&'a Proc>) -> Self {
        Self {
            key,
            name: members[0].name.clone(),
            cpu: members.iter().map(|p| p.cpu).sum::<f32>().min(100.0),
            mem: members.iter().map(|p| p.mem).sum(),
            disk: members.iter().map(|p| p.disk_bps).sum(),
            gpu: members.iter().map(|p| p.gpu).sum::<f32>().min(100.0),
            members,
        }
    }
    fn lead(&self) -> &'a Proc {
        // The member with a window (or the oldest one) represents the group.
        self.members.iter().copied().find(|p| p.window.is_some()).unwrap_or_else(|| {
            self.members.iter().copied().max_by_key(|p| p.age_secs).unwrap_or(self.members[0])
        })
    }
}

enum Row<'a> {
    Section(Section, usize),
    Group(Group<'a>),
    Proc(&'a Proc, bool),
}

fn classify(g: &Group, pinned: &[String]) -> Section {
    if pinned.iter().any(|n| n.eq_ignore_ascii_case(&g.name)) {
        return Section::Pinned;
    }
    if g.members.iter().any(|p| p.window.is_some() && p.session != 0) {
        return Section::Apps;
    }
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let lead = g.members[0];
    let system_path = lead.exe.as_ref().is_none_or(|e| e.to_lowercase().starts_with(&windir));
    if lead.session == 0 || system_path { Section::Windows } else { Section::Background }
}

const COLS: [Col; 7] = [
    col("Name", 0.0, SortCol::Name, false),
    col("Status", 100.0, SortCol::Status, false),
    col("PID", 70.0, SortCol::Pid, true),
    col("CPU", 82.0, SortCol::Cpu, true),
    col("Memory", 100.0, SortCol::Mem, true),
    col("Disk", 92.0, SortCol::Disk, true),
    col("GPU", 74.0, SortCol::Gpu, true),
];

impl App {
    pub(crate) fn page_processes(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let p = self.palette;
        let sort_state = (self.sort.0, self.sort.1, self.settings.group_processes);
        let frozen = self.list_frozen(ui) && self.rank_sort == Some(sort_state);

        // Toolbar.
        ui.horizontal(|ui| {
            widgets::section_title(ui, "Processes", &format!("{} running", snap.procs.len().saturating_sub(1)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let target = self.selected_target();
                if widgets::pill_button(ui, "End task", theme::DANGER, true, target.is_some()).clicked() {
                    if let Some(t) = target {
                        self.request_end(t.pids.clone(), t.desc.to_string(), std::slice::from_ref(&t.name));
                    }
                }
                if widgets::pill_button(ui, "+  Run new task", p.accent, false, true).clicked() {
                    self.run_dialog = Some((String::new(), false));
                }
                if frozen {
                    ui.label(egui::RichText::new("⏸ order paused").font(theme::font(12.0)).color(theme::TEXT_FAINT))
                        .on_hover_text("Rows stay in place while a process is selected or your mouse is over the list, so nothing moves under your click. Press Esc to deselect.");
                }
                let mut grouped = self.settings.group_processes;
                ui.label(egui::RichText::new("Group").color(theme::TEXT_DIM));
                if widgets::toggle(ui, &mut grouped, p.accent).changed() {
                    self.settings.group_processes = grouped;
                    self.save_settings();
                }
            });
        });
        ui.add_space(6.0);

        // Build groups.
        let mut by_name: Vec<(String, Vec<&Proc>)> = Vec::new();
        let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for pr in snap.procs.iter().filter(|p| p.pid != 0) {
            if !matches(&self.search, &[&pr.name, &pr.desc, &pr.pid.to_string()]) {
                continue;
            }
            let key = if self.settings.group_processes { pr.name.to_lowercase() } else { format!("{}#{}", pr.name.to_lowercase(), pr.pid) };
            match index.get(&key) {
                Some(&i) => by_name[i].1.push(pr),
                None => {
                    index.insert(key.clone(), by_name.len());
                    by_name.push((key, vec![pr]));
                }
            }
        }
        let mut sections: Vec<(Section, Vec<Group>)> =
            [Section::Pinned, Section::Apps, Section::Background, Section::Windows].into_iter().map(|s| (s, Vec::new())).collect();
        for (key, members) in by_name {
            let g = Group::new(key, members);
            let s = classify(&g, &self.settings.pinned);
            sections.iter_mut().find(|(k, _)| *k == s).unwrap().1.push(g);
        }
        let (col_, desc) = self.sort;
        for (_, groups) in sections.iter_mut() {
            groups.sort_by(|a, b| {
                let o = match col_ {
                    SortCol::Name => a.lead().desc.to_lowercase().cmp(&b.lead().desc.to_lowercase()),
                    SortCol::Pid => a.lead().pid.cmp(&b.lead().pid),
                    SortCol::Status => a.lead().suspended.cmp(&b.lead().suspended),
                    SortCol::Mem => a.mem.cmp(&b.mem),
                    SortCol::Disk => a.disk.total_cmp(&b.disk),
                    SortCol::Gpu => a.gpu.total_cmp(&b.gpu),
                    _ => a.cpu.total_cmp(&b.cpu),
                };
                let o = if desc { o.reverse() } else { o };
                o.then_with(|| a.name.cmp(&b.name))
            });
            for g in groups.iter_mut() {
                g.members.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)));
            }
            if frozen {
                // Keep last frame's order; new rows go after the existing ones.
                groups.sort_by_key(|g| self.rank_groups.get(&g.key).copied().unwrap_or(usize::MAX));
                for g in groups.iter_mut() {
                    g.members.sort_by_key(|m| self.rank_procs.get(&m.pid).copied().unwrap_or(usize::MAX));
                }
            }
        }
        if !frozen {
            self.rank_groups.clear();
            self.rank_procs.clear();
            let mut gi = 0;
            let mut pi = 0;
            for (_, groups) in &sections {
                for g in groups {
                    self.rank_groups.insert(g.key.clone(), gi);
                    gi += 1;
                    for m in &g.members {
                        self.rank_procs.insert(m.pid, pi);
                        pi += 1;
                    }
                }
            }
            self.rank_sort = Some(sort_state);
        }

        // Flatten into rows.
        let mut rows: Vec<Row> = Vec::new();
        for (s, groups) in sections {
            if groups.is_empty() {
                continue;
            }
            rows.push(Row::Section(s, groups.iter().map(|g| g.members.len()).sum()));
            if self.collapsed.contains(s.key()) {
                continue;
            }
            for g in groups {
                if g.members.len() == 1 {
                    rows.push(Row::Proc(g.members[0], false));
                } else {
                    let open = self.expanded.contains(&g.name) || !self.search.is_empty();
                    let children: Vec<&Proc> = if open { g.members.clone() } else { Vec::new() };
                    rows.push(Row::Group(g));
                    for c in children {
                        rows.push(Row::Proc(c, true));
                    }
                }
            }
        }

        // Header with totals.
        let mem_pct = if snap.mem_total > 0 { snap.mem_used as f32 / snap.mem_total as f32 * 100.0 } else { 0.0 };
        let disk = snap.disks.iter().map(|d| d.active).fold(0.0, f32::max);
        let gpu = snap.gpus.iter().map(|g| g.util).fold(0.0, f32::max);
        let totals = [
            None,
            None,
            None,
            Some((format!("{:.0}%", snap.cpu), theme::CPU)),
            Some((format!("{:.0}%", mem_pct), theme::MEM)),
            Some((format!("{:.0}%", disk), theme::DISK)),
            Some((format!("{:.0}%", gpu), theme::GPU)),
        ];
        let xs = header(ui, &COLS, &mut self.sort, Some(&totals), p.accent2);

        let mem_scale = (snap.mem_total as f64 * 0.25).max(1.0);
        let mut clicked_section: Option<&'static str> = None;
        let mut toggle_group: Option<Arc<str>> = None;
        let mut new_sel: Option<Selection> = None;
        let mut menu_target: Option<Target> = None;

        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
                    let painter = ui.painter();
                    let cell = |i: usize| -> Rect {
                        let (x, w) = xs[i];
                        Rect::from_min_size(Pos2::new(rect.left() + x, rect.top()), Vec2::new(w, ROW_H))
                    };
                    match row {
                        Row::Section(s, count) => {
                            let open = !self.collapsed.contains(s.key());
                            if resp.hovered() {
                                painter.rect_filled(rect, egui::CornerRadius::same(9), alpha(Color32::WHITE, 0.04));
                            }
                            widgets::chevron(painter, Pos2::new(rect.left() + 16.0, rect.center().y), 9.0, open, theme::TEXT_FAINT);
                            painter.text(
                                Pos2::new(rect.left() + 28.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                format!("{} ({})", s.key(), count),
                                theme::semibold(13.5),
                                if *s == Section::Pinned { p.accent2 } else { p.accent },
                            );
                            if resp.clicked() {
                                clicked_section = Some(s.key());
                            }
                        }
                        Row::Group(g) => {
                            let selected = self.selected == Some(Selection::Group(g.name.clone()));
                            row_bg(painter, rect, resp.hovered(), selected, p.accent);
                            let lead = g.lead();
                            let open = self.expanded.contains(&g.name) || !self.search.is_empty();
                            let name_r = cell(0);
                            widgets::chevron(painter, Pos2::new(name_r.left() + 16.0, rect.center().y), 8.0, open, theme::TEXT_DIM);
                            let icon = Rect::from_center_size(Pos2::new(name_r.left() + 38.0, rect.center().y), Vec2::splat(18.0));
                            widgets::process_icon(painter, icon, self.icon(&lead.exe), &lead.desc);
                            let label = format!("{} ({})", lead.desc, g.members.len());
                            let tr = Rect::from_min_max(Pos2::new(icon.right() + 2.0, rect.top()), name_r.right_bottom());
                            cell_text(painter, tr, &label, theme::font(13.5), theme::TEXT, false);
                            let suspended = g.members.iter().all(|m| m.suspended);
                            self.status_cell(painter, cell(1), suspended);
                            self.number_cells(painter, &cell, g.cpu, g.mem, g.disk, g.gpu, mem_scale, None);
                            if resp.clicked() {
                                if ui.input(|i| i.pointer.interact_pos()).is_some_and(|pos| pos.x < icon.left()) {
                                    toggle_group = Some(g.name.clone());
                                }
                                new_sel = Some(Selection::Group(g.name.clone()));
                            }
                            if resp.double_clicked() {
                                match lead.window {
                                    Some(h) => crate::win::switch_to_window(h),
                                    None => toggle_group = Some(g.name.clone()),
                                }
                            }
                            let tip = lead.exe.as_deref().unwrap_or(&lead.name).to_string();
                            let resp = resp.on_hover_text_at_pointer(tip);
                            let target = Target::group(&g.members);
                            resp.context_menu(|ui| {
                                menu_target = Some(target.clone());
                                self.process_menu(ui, &target);
                            });
                        }
                        Row::Proc(pr, child) => {
                            let selected = self.selected == Some(Selection::Pid(pr.pid, pr.created));
                            row_bg(painter, rect, resp.hovered(), selected, p.accent);
                            let name_r = cell(0);
                            let indent = if *child { 30.0 } else { 0.0 };
                            let icon = Rect::from_center_size(Pos2::new(name_r.left() + 38.0 + indent, rect.center().y), Vec2::splat(18.0));
                            widgets::process_icon(painter, icon, self.icon(&pr.exe), &pr.desc);
                            let tr = Rect::from_min_max(Pos2::new(icon.right() + 2.0, rect.top()), name_r.right_bottom());
                            let color = if pr.suspended { theme::TEXT_FAINT } else { theme::TEXT };
                            let label: &str = if *child && pr.window.is_none() { &pr.name } else { &pr.desc };
                            cell_text(painter, tr, label, theme::font(13.5), color, false);
                            self.status_cell(painter, cell(1), pr.suspended);
                            self.number_cells(painter, &cell, pr.cpu, pr.mem, pr.disk_bps, pr.gpu, mem_scale, Some(pr.pid));
                            if resp.clicked() {
                                new_sel = Some(Selection::Pid(pr.pid, pr.created));
                            }
                            if resp.double_clicked() {
                                if let Some(h) = pr.window {
                                    crate::win::switch_to_window(h);
                                }
                            }
                            let tip = format!(
                                "{}\nPID {}  ·  {} threads  ·  {} handles\nRunning for {}",
                                pr.exe.as_deref().unwrap_or(&pr.name),
                                pr.pid,
                                pr.threads,
                                pr.handles,
                                widgets::short_age(pr.age_secs)
                            );
                            let resp = resp.on_hover_text_at_pointer(tip);
                            let target = Target::single(pr);
                            resp.context_menu(|ui| {
                                menu_target = Some(target.clone());
                                self.process_menu(ui, &target);
                            });
                        }
                    }
                }
            });
        });

        if let Some(s) = clicked_section {
            if !self.collapsed.remove(s) {
                self.collapsed.insert(s);
            }
        }
        if let Some(g) = toggle_group {
            if !self.expanded.remove(&g) {
                self.expanded.insert(g);
            }
        }
        if let Some(s) = new_sel {
            self.selected = Some(s);
        }
        if let Some(t) = menu_target {
            // Right-clicking also selects what the menu is for.
            if t.pids.len() == 1 {
                self.selected = self.pid_selection(t.pids[0]);
            } else {
                self.selected = Some(Selection::Group(t.name.clone()));
            }
        }
    }

    fn status_cell(&self, painter: &egui::Painter, r: Rect, suspended: bool) {
        if suspended {
            let pill = Rect::from_min_size(Pos2::new(r.left() + 6.0, r.center().y - 10.0), Vec2::new(84.0, 20.0));
            painter.rect_filled(pill, egui::CornerRadius::same(10), alpha(theme::WARN, 0.18));
            painter.text(pill.center(), Align2::CENTER_CENTER, "⏸ Suspended", theme::font(11.5), theme::WARN);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn number_cells(
        &self,
        painter: &egui::Painter,
        cell: &dyn Fn(usize) -> Rect,
        cpu: f32,
        mem: u64,
        disk: f64,
        gpu: f32,
        mem_scale: f64,
        pid: Option<u32>,
    ) {
        if let Some(pid) = pid {
            cell_text(painter, cell(2), &pid.to_string(), theme::font(12.5), theme::TEXT_FAINT, true);
        }
        widgets::heat(painter, cell(3), cpu / 50.0, theme::CPU);
        cell_text(painter, cell(3), &format!("{:.1}%", cpu), theme::font(13.0), theme::TEXT, true);
        widgets::heat(painter, cell(4), (mem as f64 / mem_scale) as f32, theme::MEM);
        cell_text(painter, cell(4), &widgets::bytes(mem), theme::font(13.0), theme::TEXT, true);
        widgets::heat(painter, cell(5), (disk / (50.0 * 1024.0 * 1024.0)) as f32, theme::DISK);
        cell_text(painter, cell(5), &widgets::rate(disk), theme::font(13.0), theme::TEXT, true);
        widgets::heat(painter, cell(6), gpu / 60.0, theme::GPU);
        cell_text(painter, cell(6), &format!("{:.0}%", gpu), theme::font(13.0), theme::TEXT, true);
    }
}
