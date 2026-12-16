//! Colors, fonts and the liquid-glass window background.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};
use std::sync::Arc;

use crate::settings::Accent;

/// Fixed per-resource colors so every graph reads the same everywhere.
pub const CPU: Color32 = Color32::from_rgb(167, 139, 250);
pub const MEM: Color32 = Color32::from_rgb(244, 114, 182);
pub const DISK: Color32 = Color32::from_rgb(52, 211, 153);
pub const NET: Color32 = Color32::from_rgb(251, 191, 36);
pub const GPU: Color32 = Color32::from_rgb(34, 211, 238);
pub const DANGER: Color32 = Color32::from_rgb(251, 113, 133);
pub const GOOD: Color32 = Color32::from_rgb(74, 222, 128);
pub const WARN: Color32 = Color32::from_rgb(251, 191, 36);

pub const TEXT: Color32 = Color32::from_rgb(243, 238, 255);
pub const TEXT_DIM: Color32 = Color32::from_rgb(190, 178, 220);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(140, 128, 170);

#[derive(Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub accent2: Color32,
    /// Deep tint behind the glass.
    pub base: Color32,
}

pub fn palette(a: Accent) -> Palette {
    let (accent, accent2, base) = match a {
        Accent::Amethyst => ((167, 139, 250), (232, 121, 249), (28, 16, 52)),
        Accent::Sakura => ((244, 114, 182), (251, 207, 232), (40, 16, 40)),
        Accent::Ocean => ((56, 189, 248), (129, 140, 248), (12, 24, 48)),
        Accent::Mint => ((52, 211, 153), (163, 230, 53), (10, 34, 32)),
        Accent::Sunset => ((251, 146, 60), (244, 63, 94), (42, 18, 22)),
        Accent::Aurora => ((34, 211, 238), (167, 139, 250), (14, 26, 46)),
    };
    let c = |(r, g, b): (u8, u8, u8)| Color32::from_rgb(r, g, b);
    Palette { accent: c(accent), accent2: c(accent2), base: c(base) }
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    let [r, g, b, _] = c.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_array();
    let [br, bg, bb, ba] = b.to_array();
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgba_premultiplied(l(ar, br), l(ag, bg), l(ab, bb), l(aa, ba))
}

/// Soft glassy panel fill.
pub fn glass_fill(strength: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, (strength * 255.0) as u8)
}

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let dir = std::path::Path::new(&std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
    let mut prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut semi = prop.clone();
    if let Ok(bytes) = std::fs::read(dir.join("segoeui.ttf")) {
        fonts.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes)));
        prop.insert(0, "segoe".into());
        semi.insert(0, "segoe".into());
    }
    if let Ok(bytes) = std::fs::read(dir.join("seguisb.ttf")) {
        fonts.font_data.insert("segoe-sb".into(), Arc::new(FontData::from_owned(bytes)));
        semi.insert(0, "segoe-sb".into());
    }
    fonts.families.insert(FontFamily::Proportional, prop);
    fonts.families.insert(FontFamily::Name("semibold".into()), semi);
    ctx.set_fonts(fonts);
}

pub fn apply_style(ctx: &egui::Context, p: Palette) {
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = mix(p.base, Color32::from_rgb(20, 14, 36), 0.5);
    v.window_stroke = Stroke::new(1.0, alpha(Color32::WHITE, 0.14));
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = alpha(Color32::BLACK, 0.28);
    v.faint_bg_color = alpha(Color32::WHITE, 0.04);
    v.selection.bg_fill = alpha(p.accent, 0.45);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.hyperlink_color = p.accent2;
    v.popup_shadow = egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: alpha(Color32::BLACK, 0.45) };
    v.window_shadow = v.popup_shadow;

    let w = &mut v.widgets;
    let r = CornerRadius::same(10);
    w.noninteractive.bg_fill = alpha(Color32::WHITE, 0.05);
    w.noninteractive.weak_bg_fill = alpha(Color32::WHITE, 0.04);
    w.noninteractive.bg_stroke = Stroke::new(1.0, alpha(Color32::WHITE, 0.08));
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_DIM);
    w.noninteractive.corner_radius = r;
    w.inactive.bg_fill = alpha(Color32::WHITE, 0.07);
    w.inactive.weak_bg_fill = alpha(Color32::WHITE, 0.07);
    w.inactive.bg_stroke = Stroke::new(1.0, alpha(Color32::WHITE, 0.09));
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.corner_radius = r;
    w.hovered.bg_fill = alpha(p.accent, 0.22);
    w.hovered.weak_bg_fill = alpha(p.accent, 0.22);
    w.hovered.bg_stroke = Stroke::new(1.0, alpha(p.accent, 0.55));
    w.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.hovered.corner_radius = r;
    w.active.bg_fill = alpha(p.accent, 0.38);
    w.active.weak_bg_fill = alpha(p.accent, 0.38);
    w.active.bg_stroke = Stroke::new(1.0, p.accent);
    w.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    w.active.corner_radius = r;
    w.open = w.active;

    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = true;
        s.text_styles.insert(egui::TextStyle::Body, font(13.5));
        s.text_styles.insert(egui::TextStyle::Button, font(13.5));
        s.text_styles.insert(egui::TextStyle::Small, font(11.5));
        s.text_styles.insert(egui::TextStyle::Heading, semibold(22.0));
        s.interaction.tooltip_delay = 0.35;
    });
}

/// Radial glow: a triangle fan from a solid center to a transparent rim.
pub fn glow(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let mut mesh = egui::Mesh::default();
    let segments = 48;
    mesh.colored_vertex(center, color);
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(center + Vec2::angled(a) * radius, Color32::TRANSPARENT);
    }
    for i in 1..=segments as u32 {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Vertical gradient rectangle (no rounding).
pub fn vgradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// Paints the whole window: tinted glass, liquid glow blobs, a glossy top sheen and a hairline rim.
pub fn paint_window_glass(painter: &egui::Painter, rect: Rect, p: Palette, opacity: f32, rounded: bool) {
    let radius = if rounded { 14 } else { 0 };
    let base_a = 0.45 + opacity * 0.5;
    painter.rect_filled(rect, CornerRadius::same(radius), alpha(p.base, base_a));
    let clip = painter.with_clip_rect(rect.shrink(1.0));
    glow(&clip, rect.left_top() + Vec2::new(rect.width() * 0.18, rect.height() * 0.05), rect.width() * 0.45, alpha(p.accent, 0.20));
    glow(&clip, rect.right_bottom() - Vec2::new(rect.width() * 0.12, rect.height() * 0.08), rect.width() * 0.40, alpha(p.accent2, 0.14));
    glow(&clip, Pos2::new(rect.center().x, rect.bottom()), rect.width() * 0.30, alpha(p.accent, 0.08));
    // Glossy sheen on the upper part.
    let sheen = Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + 120.0));
    vgradient(&clip, sheen, alpha(Color32::WHITE, 0.07), Color32::TRANSPARENT);
    painter.rect_stroke(
        rect.shrink(0.5),
        CornerRadius::same(radius),
        Stroke::new(1.0, alpha(Color32::WHITE, 0.16)),
        egui::StrokeKind::Inside,
    );
}

/// A frosted card.
pub fn card(painter: &egui::Painter, rect: Rect, highlight: Option<Color32>) {
    painter.rect_filled(rect, CornerRadius::same(14), alpha(Color32::WHITE, 0.055));
    let top = Rect::from_min_max(rect.left_top(), Pos2::new(rect.right(), rect.top() + rect.height().min(40.0)));
    let clip = painter.with_clip_rect(top);
    clip.rect_filled(rect, CornerRadius::same(14), alpha(Color32::WHITE, 0.025));
    let stroke = match highlight {
        Some(c) => Stroke::new(1.2, alpha(c, 0.8)),
        None => Stroke::new(1.0, alpha(Color32::WHITE, 0.09)),
    };
    painter.rect_stroke(rect, CornerRadius::same(14), stroke, egui::StrokeKind::Inside);
}

/// Stable, pleasant hue for an arbitrary string (used for icon-less processes).
pub fn hash_color(s: &str) -> Color32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h ^= b.to_ascii_lowercase() as u32;
        h = h.wrapping_mul(16777619);
    }
    let hue = (h % 360) as f32 / 360.0;
    egui::ecolor::Hsva::new(hue, 0.55, 0.95, 1.0).into()
}
