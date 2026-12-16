//! Small custom widgets: toggle switch, graphs, pills, formatting helpers.

use eframe::egui::{self, Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::collector::{Ring, HISTORY};
use crate::theme::{self, alpha};

// ───────────────────────────── formatting ─────────────────────────────

pub fn bytes(b: u64) -> String {
    let b = b as f64;
    const K: f64 = 1024.0;
    if b < K {
        format!("{:.0} B", b)
    } else if b < K * K {
        format!("{:.1} KB", b / K)
    } else if b < K * K * K {
        format!("{:.1} MB", b / K / K)
    } else if b < K * K * K * K {
        format!("{:.1} GB", b / K / K / K)
    } else {
        format!("{:.2} TB", b / K / K / K / K)
    }
}

pub fn rate(bps: f64) -> String {
    if bps < 0.5 {
        return "0 MB/s".into();
    }
    if bps < 1024.0 * 1024.0 {
        format!("{:.1} KB/s", bps / 1024.0)
    } else {
        format!("{:.1} MB/s", bps / 1024.0 / 1024.0)
    }
}

pub fn bits(bits_per_sec: f64) -> String {
    if bits_per_sec < 1000.0 {
        format!("{:.0} bps", bits_per_sec)
    } else if bits_per_sec < 1e6 {
        format!("{:.1} Kbps", bits_per_sec / 1e3)
    } else if bits_per_sec < 1e9 {
        format!("{:.1} Mbps", bits_per_sec / 1e6)
    } else {
        format!("{:.2} Gbps", bits_per_sec / 1e9)
    }
}

pub fn duration(secs: u64) -> String {
    let d = secs / 86400;
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    if d > 0 {
        format!("{}d {:02}:{:02}:{:02}", d, h, m, s)
    } else {
        format!("{:02}:{:02}:{:02}", h, m, s)
    }
}

pub fn short_age(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86400 {
        format!("{}h {}m", secs / 3600, (secs / 60) % 60)
    } else {
        format!("{}d {}h", secs / 86400, (secs / 3600) % 24)
    }
}

// ───────────────────────────── widgets ─────────────────────────────

/// Small filled triangle pointing down (open) or right (closed); also used for sort arrows.
pub fn chevron(painter: &egui::Painter, center: Pos2, size: f32, down: bool, color: Color32) {
    let s = size / 2.0;
    let pts = if down {
        vec![center + Vec2::new(-s, -s * 0.5), center + Vec2::new(s, -s * 0.5), center + Vec2::new(0.0, s * 0.6)]
    } else {
        vec![center + Vec2::new(-s * 0.5, -s), center + Vec2::new(s * 0.6, 0.0), center + Vec2::new(-s * 0.5, s)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub fn sort_arrow(painter: &egui::Painter, center: Pos2, descending: bool, color: Color32) {
    let s = 3.5;
    let pts = if descending {
        vec![center + Vec2::new(-s, -s * 0.6), center + Vec2::new(s, -s * 0.6), center + Vec2::new(0.0, s * 0.7)]
    } else {
        vec![center + Vec2::new(-s, s * 0.6), center + Vec2::new(s, s * 0.6), center + Vec2::new(0.0, -s * 0.7)]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// iOS-style animated switch.
pub fn toggle(ui: &mut Ui, on: &mut bool, accent: Color32) -> Response {
    let size = Vec2::new(42.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.15);
    let track = theme::mix(alpha(Color32::WHITE, 0.14), accent, t);
    ui.painter().rect_filled(rect, CornerRadius::same(12), track);
    if resp.hovered() {
        ui.painter().rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, alpha(Color32::WHITE, 0.35)), egui::StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), 9.0, Color32::WHITE);
    resp
}

/// Rounded pill button. Filled with the accent when `primary`.
pub fn pill_button(ui: &mut Ui, text: &str, color: Color32, primary: bool, enabled: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), theme::semibold(13.0), Color32::WHITE);
    let size = Vec2::new(galley.size().x + 26.0, 30.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();
    let fill = match (primary, hovered, enabled) {
        (_, _, false) => alpha(Color32::WHITE, 0.04),
        (true, false, _) => alpha(color, 0.75),
        (true, true, _) => color,
        (false, false, _) => alpha(Color32::WHITE, 0.08),
        (false, true, _) => alpha(color, 0.25),
    };
    ui.painter().rect_filled(rect, CornerRadius::same(15), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(15),
        Stroke::new(1.0, if enabled { alpha(color, if primary { 0.9 } else { 0.35 }) } else { alpha(Color32::WHITE, 0.06) }),
        egui::StrokeKind::Inside,
    );
    let text_color = if enabled { Color32::WHITE } else { theme::TEXT_FAINT };
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, theme::semibold(13.0), text_color);
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// Segmented control; returns true when the selection changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)], accent: Color32) -> bool {
    let mut changed = false;
    let h = 30.0;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), theme::font(13.0), Color32::WHITE).size().x + 24.0)
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(15), alpha(Color32::BLACK, 0.25));
    let mut x = rect.left() + 3.0;
    for ((opt, label), w) in options.iter().zip(widths) {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(w, h - 6.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", label)), Sense::click());
        let selected = *value == *opt;
        if selected {
            ui.painter().rect_filled(r, CornerRadius::same(12), alpha(accent, 0.8));
        } else if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(12), alpha(Color32::WHITE, 0.08));
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, theme::font(13.0), if selected { Color32::WHITE } else { theme::TEXT_DIM });
        if resp.clicked() && !selected {
            *value = *opt;
            changed = true;
        }
        x += w;
    }
    changed
}

/// Area graph of a 60-sample history with a soft gradient fill.
pub fn graph(painter: &egui::Painter, rect: Rect, ring: &Ring, max: f32, color: Color32, grid: bool) {
    painter.rect_filled(rect, CornerRadius::same(10), alpha(Color32::BLACK, 0.22));
    if grid {
        let stroke = Stroke::new(1.0, alpha(Color32::WHITE, 0.05));
        for i in 1..4 {
            let y = rect.top() + rect.height() * i as f32 / 4.0;
            painter.hline(rect.x_range(), y, stroke);
        }
        for i in 1..6 {
            let x = rect.left() + rect.width() * i as f32 / 6.0;
            painter.vline(x, rect.y_range(), stroke);
        }
    }
    let n = ring.0.len();
    if n < 2 || max <= 0.0 {
        painter.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, alpha(color, 0.35)), egui::StrokeKind::Inside);
        return;
    }
    let step = rect.width() / (HISTORY - 1) as f32;
    let x0 = rect.right() - step * (n - 1) as f32;
    let inner = rect.shrink2(Vec2::new(0.0, 2.0));
    let pts: Vec<Pos2> = ring
        .0
        .iter()
        .enumerate()
        .map(|(i, v)| Pos2::new(x0 + step * i as f32, inner.bottom() - (v / max).clamp(0.0, 1.0) * inner.height()))
        .collect();
    // Gradient fill: a strip of quads, bright at the line, fading to the floor.
    let mut mesh = egui::Mesh::default();
    let top_c = alpha(color, 0.38);
    let bot_c = alpha(color, 0.03);
    for (i, p) in pts.iter().enumerate() {
        mesh.colored_vertex(*p, top_c);
        mesh.colored_vertex(Pos2::new(p.x, rect.bottom()), bot_c);
        if i > 0 {
            let k = (i * 2) as u32;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k, k + 1);
        }
    }
    let clip = painter.with_clip_rect(rect);
    clip.add(egui::Shape::mesh(mesh));
    clip.add(egui::Shape::line(pts, Stroke::new(1.8, color)));
    painter.rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, alpha(color, 0.35)), egui::StrokeKind::Inside);
}

/// Horizontal usage bar.
pub fn bar(painter: &egui::Painter, rect: Rect, frac: f32, color: Color32) {
    let r = CornerRadius::same((rect.height() / 2.0) as u8);
    painter.rect_filled(rect, r, alpha(Color32::WHITE, 0.08));
    let w = rect.width() * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        let fill = Rect::from_min_size(rect.min, Vec2::new(w.max(rect.height()), rect.height()));
        painter.rect_filled(fill, r, color);
    }
}

/// Heat background for a numeric cell: stronger tint for heavier usage.
pub fn heat(painter: &egui::Painter, rect: Rect, frac: f32, color: Color32) {
    let f = frac.clamp(0.0, 1.0);
    if f <= 0.002 {
        return;
    }
    let a = 0.06 + f.sqrt() * 0.45;
    painter.rect_filled(rect.shrink2(Vec2::new(2.0, 3.0)), CornerRadius::same(6), alpha(color, a));
}

/// Process icon, or a colored initial bubble when there is no icon.
pub fn process_icon(painter: &egui::Painter, rect: Rect, tex: Option<&egui::TextureHandle>, name: &str) {
    if let Some(t) = tex {
        painter.image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    } else {
        let c = theme::hash_color(name);
        painter.rect_filled(rect, CornerRadius::same(5), alpha(c, 0.85));
        let ch = name.chars().next().unwrap_or('?').to_ascii_uppercase();
        painter.text(rect.center(), Align2::CENTER_CENTER, ch, theme::semibold(rect.height() * 0.62), Color32::from_rgb(25, 18, 40));
    }
}

/// Section title with an optional right-aligned subtitle.
pub fn section_title(ui: &mut Ui, title: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).font(theme::semibold(20.0)).color(theme::TEXT));
        if !subtitle.is_empty() {
            ui.add_space(6.0);
            ui.label(egui::RichText::new(subtitle).font(theme::font(13.0)).color(theme::TEXT_FAINT));
        }
    });
}

/// Search box with rounded glass styling.
pub fn search_box(ui: &mut Ui, text: &mut String, width: f32, id: egui::Id) -> Response {
    let frame = egui::Frame::new()
        .fill(alpha(Color32::BLACK, 0.25))
        .stroke(Stroke::new(1.0, alpha(Color32::WHITE, 0.10)))
        .corner_radius(CornerRadius::same(15))
        .inner_margin(egui::Margin::symmetric(10, 4));
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("🔍").color(theme::TEXT_FAINT).size(13.0));
                let r = ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(egui::Frame::NONE)
                        .hint_text("Search processes, PIDs, services…")
                        .desired_width(width - 60.0),
                );
                if !text.is_empty() && ui.add(egui::Button::new("✕").frame(false).small()).clicked() {
                    text.clear();
                }
                r
            })
            .inner
        })
        .inner
}
