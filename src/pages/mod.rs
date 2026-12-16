//! Pages and the shared table helpers they use.

pub mod details;
pub mod performance;
pub mod processes;
pub mod services;
pub mod settings_page;
pub mod startup;
pub mod users;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::app::SortCol;
use crate::theme::{self, alpha};

pub const ROW_H: f32 = 32.0;

pub struct Col {
    pub label: &'static str,
    /// Fixed width; 0 means "take the remaining space" (one flexible column per table).
    pub width: f32,
    pub sort: Option<SortCol>,
    pub right: bool,
}

pub const fn col(label: &'static str, width: f32, sort: SortCol, right: bool) -> Col {
    Col { label, width, sort: Some(sort), right }
}

/// x offset and width of every column inside `total` width.
pub fn layout_cols(cols: &[Col], total: f32) -> Vec<(f32, f32)> {
    let fixed: f32 = cols.iter().map(|c| c.width).sum();
    let flex = (total - fixed).max(120.0);
    let mut x = 0.0;
    cols.iter()
        .map(|c| {
            let w = if c.width == 0.0 { flex } else { c.width };
            let r = (x, w);
            x += w;
            r
        })
        .collect()
}

/// Truncated single-line text inside a cell.
pub fn cell_text(painter: &egui::Painter, rect: Rect, text: &str, font: FontId, color: Color32, right: bool) {
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() - 16.0).max(10.0));
    let galley = painter.layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    let x = if right { rect.right() - 10.0 - galley.size().x } else { rect.left() + 8.0 };
    painter.galley(Pos2::new(x, y), galley, color);
}

/// Clickable sort header. `totals` optionally shows a big colored number above each label
/// (Task Manager style "23% CPU").
pub fn header(
    ui: &mut Ui,
    cols: &[Col],
    sort: &mut (SortCol, bool),
    totals: Option<&[Option<(String, Color32)>]>,
    accent: Color32,
) -> Vec<(f32, f32)> {
    let h = if totals.is_some() { 46.0 } else { 30.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    let xs = layout_cols(cols, rect.width());
    ui.painter().rect_filled(rect, CornerRadius::same(10), alpha(Color32::WHITE, 0.045));
    for (i, (c, (x, w))) in cols.iter().zip(&xs).enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left() + x, rect.top()), Vec2::new(*w, h));
        let resp = ui.interact(r, ui.scope_id().with(("hdr", c.label, i)), Sense::click());
        if resp.hovered() && c.sort.is_some() {
            ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(8), alpha(Color32::WHITE, 0.05));
        }
        let active = c.sort.is_some_and(|s| s == sort.0);
        let label = c.label.to_string();
        let color = if active { accent } else { theme::TEXT_DIM };
        let label_y = if totals.is_some() { r.top() + 33.0 } else { r.center().y };
        if let Some(Some((big, bc))) = totals.and_then(|t| t.get(i)) {
            let (ax, px) = if c.right { (Align2::RIGHT_CENTER, r.right() - 10.0) } else { (Align2::LEFT_CENTER, r.left() + 8.0) };
            ui.painter().text(Pos2::new(px, r.top() + 15.0), ax, big, theme::semibold(15.0), *bc);
        }
        let (ax, px) = if c.right { (Align2::RIGHT_CENTER, r.right() - 10.0) } else { (Align2::LEFT_CENTER, r.left() + 8.0) };
        let lr = ui.painter().text(Pos2::new(px, label_y), ax, &label, if totals.is_some() { theme::font(11.5) } else { theme::semibold(12.0) }, color);
        if active {
            let ax_x = if c.right { lr.left() - 8.0 } else { lr.right() + 8.0 };
            crate::widgets::sort_arrow(ui.painter(), Pos2::new(ax_x, lr.center().y), sort.1, color);
        }
        if resp.clicked() {
            if let Some(s) = c.sort {
                if sort.0 == s {
                    sort.1 = !sort.1;
                } else {
                    // Numbers default to biggest first, names to A→Z.
                    *sort = (s, !matches!(s, SortCol::Name | SortCol::Path | SortCol::Status));
                }
            }
        }
        if c.sort.is_some() {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }
    ui.add_space(4.0);
    xs
}

/// Background for a table row: hover and selection states.
pub fn row_bg(painter: &egui::Painter, rect: Rect, hovered: bool, selected: bool, accent: Color32) {
    if selected {
        painter.rect_filled(rect, CornerRadius::same(9), alpha(accent, 0.30));
        painter.rect_stroke(rect, CornerRadius::same(9), Stroke::new(1.0, alpha(accent, 0.65)), egui::StrokeKind::Inside);
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(9), alpha(Color32::WHITE, 0.06));
    }
}

pub fn matches(search: &str, fields: &[&str]) -> bool {
    if search.is_empty() {
        return true;
    }
    let s = search.to_lowercase();
    fields.iter().any(|f| f.to_lowercase().contains(&s))
}

/// A row of "label: value" stat tiles.
pub fn stat_tiles(ui: &mut Ui, items: &[(&str, String, Color32)]) {
    let w = ui.available_width();
    let per_row = ((w / 170.0).floor() as usize).clamp(1, 6);
    let tile_w = (w - (per_row as f32 - 1.0) * 8.0) / per_row as f32;
    for chunk in items.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (label, value, color) in chunk {
                let (r, _) = ui.allocate_exact_size(Vec2::new(tile_w, 54.0), Sense::hover());
                theme::card(ui.painter(), r, None);
                ui.painter().text(Pos2::new(r.left() + 12.0, r.top() + 16.0), Align2::LEFT_CENTER, *label, theme::font(11.5), theme::TEXT_FAINT);
                ui.painter().text(Pos2::new(r.left() + 12.0, r.top() + 36.0), Align2::LEFT_CENTER, value, theme::semibold(16.0), *color);
            }
        });
        ui.add_space(2.0);
    }
}
