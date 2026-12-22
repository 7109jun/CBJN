//! Light theme and the colours shared by the desktop shell.

use eframe::egui;
use egui::{Color32, CornerRadius, Stroke, Visuals};

pub const ACCENT: Color32 = Color32::from_rgb(0x2b, 0x6c, 0xd9);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(0xdb, 0xe8, 0xfb);
pub const TASKBAR: Color32 = Color32::from_rgb(0xf3, 0xf5, 0xf9);
pub const TITLE: Color32 = Color32::from_rgb(0xe9, 0xee, 0xf6);
pub const TITLE_INACTIVE: Color32 = Color32::from_rgb(0xf2, 0xf4, 0xf8);
pub const BORDER: Color32 = Color32::from_rgb(0xc9, 0xd1, 0xdd);
pub const TEXT: Color32 = Color32::from_rgb(0x1f, 0x25, 0x30);
pub const MUTED: Color32 = Color32::from_rgb(0x6a, 0x74, 0x85);
pub const DANGER: Color32 = Color32::from_rgb(0xc6, 0x28, 0x28);

pub fn apply(ctx: &egui::Context) {
    let mut v = Visuals::light();
    v.override_text_color = Some(TEXT);
    v.panel_fill = Color32::from_rgb(0xfb, 0xfc, 0xfe);
    v.window_fill = Color32::from_rgb(0xfb, 0xfc, 0xfe);
    v.window_stroke = Stroke::new(1.0, BORDER);
    v.window_corner_radius = CornerRadius::same(8);
    v.selection.bg_fill = ACCENT_SOFT;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
    });
}
