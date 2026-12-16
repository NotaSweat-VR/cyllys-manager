//! Performance page: resource cards on the left, a large live graph and stats on the right.

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Vec2};

use super::stat_tiles;
use crate::app::{App, PerfSel};
use crate::collector::Ring;
use crate::theme::{self, alpha};
use crate::widgets;

struct Card {
    sel: PerfSel,
    title: String,
    value: String,
    color: Color32,
    ring: Ring,
    max: f32,
}

impl App {
    pub(crate) fn page_performance(&mut self, ui: &mut egui::Ui) {
        let snap = self.snap.clone();
        let p = self.palette;

        let mut cards = vec![
            Card { sel: PerfSel::Cpu, title: "CPU".into(), value: format!("{:.0}%  {:.2} GHz", snap.cpu, snap.cpu_freq_mhz as f32 / 1000.0), color: theme::CPU, ring: snap.hist_cpu.clone(), max: 100.0 },
            Card {
                sel: PerfSel::Mem,
                title: "Memory".into(),
                value: format!(
                    "{} / {} ({:.0}%)",
                    widgets::bytes(snap.mem_used),
                    widgets::bytes(snap.mem_total),
                    if snap.mem_total > 0 { snap.mem_used as f32 / snap.mem_total as f32 * 100.0 } else { 0.0 }
                ),
                color: theme::MEM,
                ring: snap.hist_mem.clone(),
                max: 100.0,
            },
        ];
        for (i, d) in snap.disks.iter().enumerate() {
            cards.push(Card { sel: PerfSel::Disk(i), title: d.name.clone(), value: format!("{:.0}%", d.active), color: theme::DISK, ring: d.hist.clone(), max: 100.0 });
        }
        for (i, n) in snap.nets.iter().enumerate() {
            cards.push(Card {
                sel: PerfSel::Net(i),
                title: n.name.clone(),
                value: format!("↑ {}  ↓ {}", widgets::bits(n.tx_bps * 8.0), widgets::bits(n.rx_bps * 8.0)),
                color: theme::NET,
                ring: n.hist.clone(),
                max: n.hist.max().max(100_000.0) * 1.15,
            });
        }
        for (i, g) in snap.gpus.iter().enumerate() {
            cards.push(Card { sel: PerfSel::Gpu(i), title: format!("GPU {}", i), value: format!("{:.0}%", g.util), color: theme::GPU, ring: g.hist.clone(), max: 100.0 });
        }
        if !cards.iter().any(|c| c.sel == self.perf_sel) {
            self.perf_sel = PerfSel::Cpu;
        }

        let full = ui.available_rect_before_wrap();
        let list = Rect::from_min_size(full.min, Vec2::new(250.0, full.height()));
        let detail = Rect::from_min_max(Pos2::new(list.right() + 14.0, full.top()), full.max);

        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            egui::ScrollArea::vertical().id_salt("perf-list").auto_shrink([false, false]).show(ui, |ui| {
                for c in &cards {
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, 70.0), Sense::click());
                    let sel = self.perf_sel == c.sel;
                    theme::card(ui.painter(), r, if sel { Some(c.color) } else { None });
                    if sel {
                        ui.painter().rect_filled(r, egui::CornerRadius::same(14), alpha(c.color, 0.10));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(r, egui::CornerRadius::same(14), alpha(Color32::WHITE, 0.04));
                    }
                    let g = Rect::from_min_size(r.min + Vec2::new(10.0, 12.0), Vec2::new(78.0, 46.0));
                    widgets::graph(ui.painter(), g, &c.ring, c.max, c.color, false);
                    let tx = g.right() + 12.0;
                    super::cell_text(ui.painter(), Rect::from_min_max(Pos2::new(tx - 8.0, r.top() + 10.0), Pos2::new(r.right(), r.top() + 34.0)), &c.title, theme::semibold(14.0), theme::TEXT, false);
                    super::cell_text(ui.painter(), Rect::from_min_max(Pos2::new(tx - 8.0, r.top() + 34.0), Pos2::new(r.right(), r.top() + 58.0)), &c.value, theme::font(12.0), c.color, false);
                    if resp.clicked() {
                        self.perf_sel = c.sel;
                    }
                    ui.add_space(4.0);
                }
            });
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(detail).layout(egui::Layout::top_down(egui::Align::Min)), |ui| {
            egui::ScrollArea::vertical().id_salt("perf-detail").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(detail.width() - 8.0);
                match self.perf_sel {
                    PerfSel::Cpu => self.perf_cpu(ui),
                    PerfSel::Mem => self.perf_mem(ui),
                    PerfSel::Disk(i) => self.perf_disk(ui, i),
                    PerfSel::Net(i) => self.perf_net(ui, i),
                    PerfSel::Gpu(i) => self.perf_gpu(ui, i),
                }
                let _ = p;
            });
        });
    }

    fn detail_header(&self, ui: &mut egui::Ui, title: &str, subtitle: &str, color: Color32) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).font(theme::semibold(26.0)).color(color));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(subtitle).font(theme::font(14.0)).color(theme::TEXT_DIM));
            });
        });
        ui.add_space(4.0);
    }

    fn big_graph(&self, ui: &mut egui::Ui, ring: &Ring, max: f32, color: Color32, caption: &str, top_label: &str) {
        let h = (ui.available_height() * 0.5).clamp(180.0, 340.0);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h + 20.0), Sense::hover());
        let painter = ui.painter();
        painter.text(r.left_top(), Align2::LEFT_TOP, caption, theme::font(12.0), theme::TEXT_FAINT);
        painter.text(r.right_top(), Align2::RIGHT_TOP, top_label, theme::font(12.0), theme::TEXT_FAINT);
        let g = Rect::from_min_max(r.min + Vec2::new(0.0, 20.0), r.max);
        widgets::graph(painter, g, ring, max, color, true);
        painter.text(g.left_bottom() + Vec2::new(6.0, -4.0), Align2::LEFT_BOTTOM, "60 seconds", theme::font(11.0), theme::TEXT_FAINT);
        ui.add_space(10.0);
    }

    fn perf_cpu(&mut self, ui: &mut egui::Ui) {
        let s = self.snap.clone();
        self.detail_header(ui, "CPU", &s.cpu_name, theme::CPU);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Per-core view").color(theme::TEXT_DIM));
            let mut v = self.settings.show_per_core;
            if widgets::toggle(ui, &mut v, theme::CPU).changed() {
                self.settings.show_per_core = v;
                self.save_settings();
            }
        });
        ui.add_space(6.0);
        if self.settings.show_per_core && !s.hist_cores.is_empty() {
            let n = s.hist_cores.len();
            let cols = ((n as f32).sqrt().ceil() as usize).max(2);
            let w = ui.available_width();
            let cell_w = (w - (cols as f32 - 1.0) * 6.0) / cols as f32;
            let cell_h = 70.0;
            for chunk in s.hist_cores.chunks(cols).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (j, ring) in chunk.1.iter().enumerate() {
                        let idx = chunk.0 * cols + j;
                        let (r, _) = ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::hover());
                        widgets::graph(ui.painter(), r, ring, 100.0, theme::CPU, false);
                        ui.painter().text(r.left_top() + Vec2::new(8.0, 6.0), Align2::LEFT_TOP, format!("CPU {}  {:.0}%", idx, ring.last()), theme::font(11.0), theme::TEXT_DIM);
                    }
                });
                ui.add_space(6.0);
            }
            ui.add_space(6.0);
        } else {
            self.big_graph(ui, &s.hist_cpu, 100.0, theme::CPU, "% Utilization", "100%");
        }
        stat_tiles(
            ui,
            &[
                ("Utilization", format!("{:.0}%", s.cpu), theme::CPU),
                ("Speed", format!("{:.2} GHz", s.cpu_freq_mhz as f32 / 1000.0), theme::TEXT),
                ("Processes", s.perf.processes.to_string(), theme::TEXT),
                ("Threads", s.perf.threads.to_string(), theme::TEXT),
                ("Handles", s.perf.handles.to_string(), theme::TEXT),
                ("Up time", widgets::duration(s.uptime), theme::TEXT),
                ("Cores", s.physical_cores.to_string(), theme::TEXT),
                ("Logical processors", s.logical_cores.to_string(), theme::TEXT),
            ],
        );
    }

    fn perf_mem(&mut self, ui: &mut egui::Ui) {
        let s = self.snap.clone();
        self.detail_header(ui, "Memory", &format!("{} total", widgets::bytes(s.mem_total)), theme::MEM);
        self.big_graph(ui, &s.hist_mem, 100.0, theme::MEM, "Memory usage", &widgets::bytes(s.mem_total));

        // Composition bar: in use / cached / free.
        ui.label(egui::RichText::new("Memory composition").font(theme::font(12.0)).color(theme::TEXT_FAINT));
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
        let total = s.mem_total.max(1) as f32;
        let used = s.mem_used as f32 / total;
        let cached = (s.perf.system_cache.min(s.mem_avail) as f32 / total).min(1.0 - used);
        let painter = ui.painter();
        painter.rect_filled(r, egui::CornerRadius::same(8), alpha(Color32::WHITE, 0.07));
        let used_r = Rect::from_min_size(r.min, Vec2::new(r.width() * used, r.height()));
        painter.rect_filled(used_r, egui::CornerRadius { nw: 8, sw: 8, ne: 0, se: 0 }, alpha(theme::MEM, 0.85));
        let cached_r = Rect::from_min_size(Pos2::new(used_r.right(), r.top()), Vec2::new(r.width() * cached, r.height()));
        painter.rect_filled(cached_r, egui::CornerRadius::ZERO, alpha(theme::MEM, 0.35));
        ui.horizontal(|ui| {
            for (label, c) in [("In use", alpha(theme::MEM, 0.85)), ("Cached", alpha(theme::MEM, 0.35)), ("Free", alpha(Color32::WHITE, 0.15))] {
                let (d, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter().rect_filled(d, egui::CornerRadius::same(3), c);
                ui.label(egui::RichText::new(label).font(theme::font(12.0)).color(theme::TEXT_DIM));
                ui.add_space(8.0);
            }
        });
        ui.add_space(8.0);
        stat_tiles(
            ui,
            &[
                ("In use", widgets::bytes(s.mem_used), theme::MEM),
                ("Available", widgets::bytes(s.mem_avail), theme::TEXT),
                ("Committed", format!("{} / {}", widgets::bytes(s.perf.commit_total), widgets::bytes(s.perf.commit_limit)), theme::TEXT),
                ("Cached", widgets::bytes(s.perf.system_cache), theme::TEXT),
                ("Paged pool", widgets::bytes(s.perf.kernel_paged), theme::TEXT),
                ("Non-paged pool", widgets::bytes(s.perf.kernel_nonpaged), theme::TEXT),
                ("Page file", format!("{} / {}", widgets::bytes(s.swap_used), widgets::bytes(s.swap_total)), theme::TEXT),
            ],
        );
    }

    fn perf_disk(&mut self, ui: &mut egui::Ui, i: usize) {
        let s = self.snap.clone();
        let Some(d) = s.disks.get(i) else { return };
        self.detail_header(ui, &d.name, "Physical disk", theme::DISK);
        self.big_graph(ui, &d.hist, 100.0, theme::DISK, "Active time", "100%");
        stat_tiles(
            ui,
            &[
                ("Active time", format!("{:.0}%", d.active), theme::DISK),
                ("Read speed", widgets::rate(d.read_bps), theme::TEXT),
                ("Write speed", widgets::rate(d.write_bps), theme::TEXT),
            ],
        );
        ui.add_space(8.0);
        ui.label(egui::RichText::new("Volumes").font(theme::semibold(15.0)));
        ui.add_space(2.0);
        for v in &s.volumes {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 56.0), Sense::hover());
            theme::card(ui.painter(), r, None);
            let used = v.total.saturating_sub(v.avail);
            let frac = if v.total > 0 { used as f32 / v.total as f32 } else { 0.0 };
            let label = if v.label.is_empty() { v.mount.clone() } else { format!("{} ({})", v.label, v.mount.trim_end_matches('\\')) };
            let painter = ui.painter();
            painter.text(r.left_top() + Vec2::new(14.0, 10.0), Align2::LEFT_TOP, format!("💽  {}", label), theme::semibold(13.5), theme::TEXT);
            painter.text(
                r.right_top() + Vec2::new(-14.0, 10.0),
                Align2::RIGHT_TOP,
                format!("{} free of {} · {}{}", widgets::bytes(v.avail), widgets::bytes(v.total), v.fs, if v.removable { " · removable" } else { "" }),
                theme::font(12.0),
                theme::TEXT_DIM,
            );
            let color = if frac > 0.9 { theme::DANGER } else { theme::DISK };
            widgets::bar(painter, Rect::from_min_size(r.left_top() + Vec2::new(14.0, 36.0), Vec2::new(r.width() - 28.0, 8.0)), frac, color);
            ui.add_space(4.0);
        }
    }

    fn perf_net(&mut self, ui: &mut egui::Ui, i: usize) {
        let s = self.snap.clone();
        let Some(n) = s.nets.get(i) else { return };
        let link = n.link_bps.map(|b| format!("Link speed {}", widgets::bits(b as f64))).unwrap_or_default();
        self.detail_header(ui, &n.name, &link, theme::NET);
        let max = n.hist.max().max(100_000.0) * 1.15;
        self.big_graph(ui, &n.hist, max, theme::NET, "Throughput", &widgets::bits(max as f64));
        stat_tiles(
            ui,
            &[
                ("Send", widgets::bits(n.tx_bps * 8.0), theme::NET),
                ("Receive", widgets::bits(n.rx_bps * 8.0), theme::NET),
                ("Send (bytes)", widgets::rate(n.tx_bps), theme::TEXT),
                ("Receive (bytes)", widgets::rate(n.rx_bps), theme::TEXT),
            ],
        );
    }

    fn perf_gpu(&mut self, ui: &mut egui::Ui, i: usize) {
        let s = self.snap.clone();
        let Some(g) = s.gpus.get(i) else { return };
        self.detail_header(ui, &format!("GPU {}", i), &g.name, theme::GPU);
        self.big_graph(ui, &g.hist, 100.0, theme::GPU, "Utilization", "100%");
        if g.mem_total > 0 {
            ui.label(egui::RichText::new("Dedicated GPU memory").font(theme::font(12.0)).color(theme::TEXT_FAINT));
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
            widgets::bar(ui.painter(), r, g.mem_used as f32 / g.mem_total as f32, theme::GPU);
            ui.add_space(8.0);
        }
        stat_tiles(
            ui,
            &[
                ("Utilization", format!("{:.0}%", g.util), theme::GPU),
                ("Dedicated memory", format!("{} / {}", widgets::bytes(g.mem_used), widgets::bytes(g.mem_total)), theme::TEXT),
            ],
        );
        // Top GPU consumers.
        let mut top: Vec<_> = s.procs.iter().filter(|p| p.gpu >= 0.5).collect();
        top.sort_by(|a, b| b.gpu.total_cmp(&a.gpu));
        if !top.is_empty() {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Using the GPU right now").font(theme::semibold(15.0)));
            for pr in top.iter().take(6) {
                let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
                let icon = Rect::from_center_size(Pos2::new(r.left() + 16.0, r.center().y), Vec2::splat(18.0));
                widgets::process_icon(ui.painter(), icon, self.icon(&pr.exe), &pr.desc);
                ui.painter().text(Pos2::new(icon.right() + 10.0, r.center().y), Align2::LEFT_CENTER, &*pr.desc, theme::font(13.0), theme::TEXT);
                ui.painter().text(Pos2::new(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, format!("{:.0}%", pr.gpu), theme::semibold(13.0), theme::GPU);
            }
        }
    }
}
