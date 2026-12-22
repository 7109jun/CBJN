//! Capture Tool: screenshot of the desktop (this app's own screen), optional delay and crop.

use eframe::egui;
use super::shared::{Action, View};
use super::theme;
use egui::{Color32, Rect, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub enum State {
    Idle,
    /// Counting down; the capture window is hidden once the countdown ends.
    Waiting(Instant),
    /// Window hidden for a couple of frames so it is not in the picture.
    Hiding(u8),
    Requested,
}

pub struct Capture {
    pub state: State,
    pub delay: u32,
    pub image: Option<Arc<egui::ColorImage>>,
    tex: Option<TextureHandle>,
    drag: Option<(egui::Pos2, egui::Pos2)>,
    pub saved: Option<String>,
    pub hidden: bool,
}

impl Default for Capture {
    fn default() -> Self {
        Self { state: State::Idle, delay: 0, image: None, tex: None, drag: None, saved: None, hidden: false }
    }
}

impl Capture {
    pub fn start(&mut self) {
        self.saved = None;
        self.state = if self.delay == 0 { State::Hiding(2) } else { State::Waiting(Instant::now() + Duration::from_secs(self.delay as u64)) };
    }

    /// Advance the state machine; returns true when a screenshot should be requested now.
    pub fn tick(&mut self, ctx: &egui::Context) -> bool {
        match &mut self.state {
            State::Waiting(t) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                if Instant::now() >= *t {
                    self.state = State::Hiding(2);
                    self.hidden = true;
                }
                false
            }
            State::Hiding(n) => {
                self.hidden = true;
                ctx.request_repaint();
                if *n == 0 {
                    self.state = State::Requested;
                    true
                } else {
                    *n -= 1;
                    false
                }
            }
            _ => false,
        }
    }

    pub fn got(&mut self, img: Arc<egui::ColorImage>) {
        self.image = Some(img);
        self.tex = None;
        self.drag = None;
        self.state = State::Idle;
        self.hidden = false;
    }

    /// Crop rectangle in image pixels `[x, y, w, h]` if the user selected an area.
    fn crop(&self, shown: Rect, img: &egui::ColorImage) -> Option<[usize; 4]> {
        let (a, b) = self.drag?;
        let sel = Rect::from_two_pos(a, b).intersect(shown);
        if sel.width() < 4.0 || sel.height() < 4.0 {
            return None;
        }
        let sx = img.resolution()[0] as f32 / shown.width();
        let sy = img.resolution()[1] as f32 / shown.height();
        let x = ((sel.min.x - shown.min.x) * sx) as usize;
        let y = ((sel.min.y - shown.min.y) * sy) as usize;
        let w = ((sel.width() * sx) as usize).min(img.resolution()[0] - x).max(1);
        let h = ((sel.height() * sy) as usize).min(img.resolution()[1] - y).max(1);
        Some([x, y, w, h])
    }

    pub fn ui(&mut self, ui: &mut Ui, v: &View, out: &mut Vec<Action>) {
        let busy = !matches!(self.state, State::Idle);
        ui.horizontal(|ui| {
            ui.label(v.t("Delay", "지연"));
            egui::ComboBox::from_id_salt("cap-delay")
                .selected_text(if self.delay == 0 { v.t("None", "없음").to_string() } else { format!("{}s", self.delay) })
                .show_ui(ui, |ui| {
                    for d in [0u32, 3, 5, 10] {
                        ui.selectable_value(&mut self.delay, d, if d == 0 { v.t("None", "없음").to_string() } else { format!("{d}s") });
                    }
                });
            if ui.add_enabled(!busy, egui::Button::new(v.t("New capture", "새로 캡처"))).clicked() {
                self.start();
            }
            if let State::Waiting(t) = &self.state {
                let left = t.saturating_duration_since(Instant::now()).as_secs() + 1;
                ui.colored_label(theme::ACCENT, format!("{left}…"));
            }
        });
        ui.colored_label(theme::MUTED, v.t("Drag on the picture to select an area to crop.", "사진 위를 드래그하면 영역을 자를 수 있어요."));
        ui.separator();
        let Some(img) = self.image.clone() else {
            ui.colored_label(theme::MUTED, v.t("No capture yet.", "아직 캡처가 없어요."));
            return;
        };
        let tex = self.tex.get_or_insert_with(|| ui.ctx().load_texture("capture", (*img).clone(), egui::TextureOptions::LINEAR)).clone();
        let avail = vec2(ui.available_width(), (ui.available_height() - 40.0).max(60.0));
        let ratio = img.resolution()[0] as f32 / img.resolution()[1] as f32;
        let mut size = vec2(avail.x, avail.x / ratio);
        if size.y > avail.y {
            size = vec2(avail.y * ratio, avail.y);
        }
        let (rect, resp) = ui.allocate_exact_size(size, Sense::drag());
        ui.painter().image(tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        ui.painter().rect_stroke(rect, 0.0, Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Outside);
        if resp.drag_started() {
            if let Some(p) = resp.interact_pointer_pos() {
                self.drag = Some((p, p));
            }
        }
        if resp.dragged() {
            if let (Some((a, _)), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
                self.drag = Some((a, p));
            }
        }
        let crop = self.crop(rect, &img);
        if let Some((a, b)) = self.drag {
            let sel = Rect::from_two_pos(a, b).intersect(rect);
            ui.painter().rect_stroke(sel, 0.0, Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Inside);
        }
        ui.horizontal(|ui| {
            let label = if crop.is_some() { v.t("selection", "선택 영역") } else { v.t("whole screen", "전체 화면") };
            ui.colored_label(theme::MUTED, label);
            if ui.button(v.t("Save PNG", "PNG 저장")).clicked() {
                out.push(Action::SaveShot { image: img.clone(), crop, to_server: false });
            }
            if ui.add_enabled(v.online, egui::Button::new(v.t("Save to server", "서버에 저장"))).clicked() {
                out.push(Action::SaveShot { image: img.clone(), crop, to_server: true });
            }
            if ui.button(v.t("Copy", "복사")).clicked() {
                let c = crop_image(&img, crop);
                ui.ctx().copy_image(c);
                out.push(Action::Toast(v.t("Copied to clipboard", "클립보드에 복사했어요").into()));
            }
            if let Some(s) = &self.saved {
                ui.colored_label(theme::MUTED, s);
            }
        });
        let _ = Color32::WHITE;
    }
}

pub fn crop_image(img: &egui::ColorImage, crop: Option<[usize; 4]>) -> egui::ColorImage {
    match crop {
        None => img.clone(),
        Some([x, y, w, h]) => {
            let mut px = Vec::with_capacity(w * h);
            for row in y..y + h {
                let start = row * img.resolution()[0] + x;
                px.extend_from_slice(&img.pixels()[start..start + w]);
            }
            egui::ColorImage::new([w, h], px)
        }
    }
}

pub fn encode_png(img: &egui::ColorImage, crop: Option<[usize; 4]>) -> anyhow::Result<Vec<u8>> {
    let c = crop_image(img, crop);
    let mut raw = Vec::with_capacity(c.pixels().len() * 4);
    for p in c.pixels() {
        raw.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
    }
    let buf = image::RgbaImage::from_raw(c.resolution()[0] as u32, c.resolution()[1] as u32, raw).ok_or_else(|| anyhow::anyhow!("bad image size"))?;
    let mut out = std::io::Cursor::new(Vec::new());
    buf.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_and_encode() {
        let px: Vec<Color32> = (0..16).map(|i| Color32::from_rgb(i as u8, 0, 0)).collect();
        let img = egui::ColorImage::new([4, 4], px);
        let c = crop_image(&img, Some([1, 1, 2, 2]));
        assert_eq!(c.resolution(), [2, 2]);
        assert_eq!(c.pixels()[0].r(), 5);
        assert_eq!(c.pixels()[3].r(), 10);
        let png = encode_png(&img, None).unwrap();
        assert_eq!(&png[1..4], b"PNG");
    }
}
