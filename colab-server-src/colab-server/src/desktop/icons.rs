//! Small vector icons drawn with the painter, so the app needs no image assets.

use eframe::egui;
use super::shared::AppKind;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

fn rr(p: &Painter, r: Rect, rad: u8, fill: Color32) {
    p.rect_filled(r, CornerRadius::same(rad), fill);
}

fn frame(p: &Painter, r: Rect, rad: u8, c: Color32, w: f32) {
    p.rect_stroke(r, CornerRadius::same(rad), Stroke::new(w, c), StrokeKind::Inside);
}

fn at(r: Rect, x: f32, y: f32) -> Pos2 {
    pos2(r.min.x + r.width() * x, r.min.y + r.height() * y)
}

fn sub(r: Rect, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::from_min_max(at(r, x0, y0), at(r, x1, y1))
}

pub fn folder(p: &Painter, r: Rect) {
    rr(p, sub(r, 0.08, 0.2, 0.46, 0.4), 2, Color32::from_rgb(0xe0, 0xa6, 0x2a));
    rr(p, sub(r, 0.08, 0.3, 0.92, 0.84), 3, Color32::from_rgb(0xf5, 0xc1, 0x4b));
    rr(p, sub(r, 0.08, 0.4, 0.92, 0.84), 3, Color32::from_rgb(0xf8, 0xcf, 0x6a));
}

pub fn file(p: &Painter, r: Rect) {
    let body = sub(r, 0.2, 0.08, 0.8, 0.92);
    rr(p, body, 2, Color32::WHITE);
    frame(p, body, 2, Color32::from_rgb(0x9a, 0xa5, 0xb8), 1.0);
    for i in 0..3 {
        let y = 0.34 + i as f32 * 0.17;
        p.line_segment([at(r, 0.32, y), at(r, 0.68, y)], Stroke::new(1.0, Color32::from_rgb(0xb4, 0xbd, 0xcc)));
    }
}

pub fn archive(p: &Painter, r: Rect) {
    let body = sub(r, 0.2, 0.08, 0.8, 0.92);
    rr(p, body, 2, Color32::from_rgb(0xea, 0xdd, 0xf7));
    frame(p, body, 2, Color32::from_rgb(0x8a, 0x6c, 0xc0), 1.0);
    rr(p, sub(r, 0.44, 0.08, 0.56, 0.7), 0, Color32::from_rgb(0x8a, 0x6c, 0xc0));
}

pub fn trash(p: &Painter, r: Rect, full: bool) {
    let c = Color32::from_rgb(0x5c, 0x6b, 0x82);
    rr(p, sub(r, 0.22, 0.28, 0.78, 0.9), 3, Color32::from_rgb(0xdd, 0xe4, 0xee));
    frame(p, sub(r, 0.22, 0.28, 0.78, 0.9), 3, c, 1.4);
    rr(p, sub(r, 0.14, 0.18, 0.86, 0.26), 2, c);
    rr(p, sub(r, 0.4, 0.1, 0.6, 0.2), 2, c);
    for x in [0.36, 0.5, 0.64] {
        p.line_segment([at(r, x, 0.4), at(r, x, 0.8)], Stroke::new(1.2, c));
    }
    if full {
        rr(p, sub(r, 0.3, 0.2, 0.5, 0.3), 1, Color32::from_rgb(0xf5, 0xc1, 0x4b));
        rr(p, sub(r, 0.5, 0.16, 0.7, 0.26), 1, Color32::from_rgb(0x7f, 0xb8, 0x6a));
    }
}

pub fn notepad(p: &Painter, r: Rect) {
    let body = sub(r, 0.16, 0.14, 0.84, 0.9);
    rr(p, body, 3, Color32::from_rgb(0xfd, 0xf6, 0xc9));
    frame(p, body, 3, Color32::from_rgb(0xc9, 0xb2, 0x4a), 1.2);
    rr(p, sub(r, 0.16, 0.14, 0.84, 0.3), 3, Color32::from_rgb(0x4d, 0x8f, 0xe0));
    for i in 0..3 {
        let y = 0.44 + i as f32 * 0.14;
        p.line_segment([at(r, 0.26, y), at(r, 0.74, y)], Stroke::new(1.0, Color32::from_rgb(0xa8, 0x9a, 0x50)));
    }
}

pub fn clock(p: &Painter, r: Rect) {
    let c = r.center();
    let rad = r.width().min(r.height()) * 0.42;
    p.circle_filled(c, rad, Color32::WHITE);
    p.circle_stroke(c, rad, Stroke::new(2.0, Color32::from_rgb(0x2b, 0x6c, 0xd9)));
    p.line_segment([c, c + vec2(0.0, -rad * 0.62)], Stroke::new(1.8, Color32::from_rgb(0x1f, 0x25, 0x30)));
    p.line_segment([c, c + vec2(rad * 0.45, rad * 0.2)], Stroke::new(1.8, Color32::from_rgb(0x1f, 0x25, 0x30)));
}

pub fn calendar(p: &Painter, r: Rect) {
    let body = sub(r, 0.14, 0.18, 0.86, 0.9);
    rr(p, body, 3, Color32::WHITE);
    frame(p, body, 3, Color32::from_rgb(0x9a, 0xa5, 0xb8), 1.2);
    rr(p, sub(r, 0.14, 0.18, 0.86, 0.38), 3, Color32::from_rgb(0xd9, 0x4a, 0x4a));
    for row in 0..2 {
        for col in 0..3 {
            let x = 0.24 + col as f32 * 0.2;
            let y = 0.5 + row as f32 * 0.19;
            rr(p, sub(r, x, y, x + 0.12, y + 0.12), 1, Color32::from_rgb(0x8c, 0x98, 0xad));
        }
    }
}

pub fn capture(p: &Painter, r: Rect) {
    let c = Color32::from_rgb(0x2b, 0x6c, 0xd9);
    for (a, b) in [
        ((0.16, 0.16), (0.16, 0.4)),
        ((0.16, 0.16), (0.4, 0.16)),
        ((0.84, 0.16), (0.6, 0.16)),
        ((0.84, 0.16), (0.84, 0.4)),
        ((0.16, 0.84), (0.16, 0.6)),
        ((0.16, 0.84), (0.4, 0.84)),
        ((0.84, 0.84), (0.6, 0.84)),
        ((0.84, 0.84), (0.84, 0.6)),
    ] {
        p.line_segment([at(r, a.0, a.1), at(r, b.0, b.1)], Stroke::new(2.4, c));
    }
    p.circle_filled(r.center(), r.width() * 0.12, Color32::from_rgb(0xd9, 0x4a, 0x4a));
}

pub fn tasks(p: &Painter, r: Rect) {
    let c = Color32::from_rgb(0x3f, 0x9a, 0x5f);
    for i in 0..3 {
        let y = 0.22 + i as f32 * 0.24;
        rr(p, sub(r, 0.16, y, 0.84, y + 0.16), 3, Color32::from_rgb(0xe3, 0xe9, 0xf1));
        rr(p, sub(r, 0.16, y, 0.16 + 0.68 * (0.9 - i as f32 * 0.3), y + 0.16), 3, c);
    }
}

/// A generic "browser" icon (orange globe), not the Firefox logo.
pub fn firefox(p: &Painter, r: Rect) {
    let c = r.center();
    let rad = r.width().min(r.height()) * 0.40;
    p.circle_filled(c, rad, Color32::from_rgb(0xff, 0x8a, 0x2b));
    let line = Stroke::new(1.6, Color32::WHITE);
    p.circle_stroke(c, rad * 0.62, line);
    p.line_segment([c - vec2(rad, 0.0), c + vec2(rad, 0.0)], line);
    p.line_segment([c - vec2(0.0, rad), c + vec2(0.0, rad)], line);
}

pub fn pc(p: &Painter, r: Rect) {
    let c = Color32::from_rgb(0x5c, 0x6b, 0x82);
    rr(p, sub(r, 0.12, 0.16, 0.88, 0.68), 3, Color32::from_rgb(0xdb, 0xe8, 0xfb));
    frame(p, sub(r, 0.12, 0.16, 0.88, 0.68), 3, c, 1.6);
    rr(p, sub(r, 0.42, 0.68, 0.58, 0.8), 0, c);
    rr(p, sub(r, 0.28, 0.8, 0.72, 0.88), 2, c);
}

pub fn app(p: &Painter, r: Rect, kind: AppKind, trash_full: bool) {
    match kind {
        AppKind::Explorer => pc(p, r),
        AppKind::Notepad => notepad(p, r),
        AppKind::Trash => trash(p, r, trash_full),
        AppKind::Clock => clock(p, r),
        AppKind::Calendar => calendar(p, r),
        AppKind::Capture => capture(p, r),
        AppKind::Jobs => tasks(p, r),
        AppKind::Firefox => firefox(p, r),
    }
}

/// Icon for a directory entry by name.
pub fn entry(p: &Painter, r: Rect, name: &str, is_dir: bool) {
    if is_dir {
        return folder(p, r);
    }
    let n = name.to_ascii_lowercase();
    if [".zip", ".tar", ".gz", ".tgz", ".7z", ".xz", ".zst", ".bz2"].iter().any(|e| n.ends_with(e)) {
        archive(p, r);
    } else {
        file(p, r);
    }
}
