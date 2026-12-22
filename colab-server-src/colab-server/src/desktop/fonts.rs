//! Font setup. egui's built-in fonts have no Korean glyphs, so a system CJK font is loaded at
//! runtime. Without one the UI falls back to English labels (no tofu boxes).

use eframe::egui;
use egui::{FontData, FontDefinitions, FontFamily};

const CANDIDATES: &[(&str, u32)] = &[
    ("C:/Windows/Fonts/malgun.ttf", 0),
    ("C:/Windows/Fonts/malgunbd.ttf", 0),
    ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 1),
    ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 1),
    ("/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc", 1),
    ("/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", 1),
    ("/usr/share/fonts/truetype/nanum/NanumGothic.ttf", 0),
    ("/usr/share/fonts/nanum/NanumGothic.ttf", 0),
    ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
    ("/Library/Fonts/AppleGothic.ttf", 0),
];

/// Returns true when Korean text can be shown.
pub fn install(ctx: &egui::Context) -> bool {
    for (path, index) in CANDIDATES {
        let Ok(bytes) = std::fs::read(path) else { continue };
        let mut data = FontData::from_owned(bytes);
        data.index = *index;
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert("cjk".into(), std::sync::Arc::new(data));
        for fam in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(fam).or_default().push("cjk".into());
        }
        ctx.set_fonts(fonts);
        return true;
    }
    false
}
