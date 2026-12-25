//! The pill surface and the logo bitmaps of the tray and window icons.
use crate::theme::{self, Palette};
use eframe::egui::{self, Color32, Rect, Stroke};

/// assets/glint.png scaled to `n` x `n` RGBA.
fn logo_rgba(n: u32) -> Vec<u8> {
    let img = image::load_from_memory(include_bytes!("../../../assets/glint.png"))
        .expect("embedded PNG is valid")
        .to_rgba8();
    image::imageops::resize(&img, n, n, image::imageops::FilterType::Lanczos3).into_raw()
}

pub fn tray_icon_image() -> tray_icon::Icon {
    tray_icon::Icon::from_rgba(logo_rgba(32), 32, 32).expect("32x32 RGBA is valid")
}

pub fn window_icon() -> egui::IconData {
    egui::IconData {
        rgba: logo_rgba(256),
        width: 256,
        height: 256,
    }
}

pub fn draw_pill(painter: &egui::Painter, rect: Rect, r: f32, pal: &Palette) {
    painter.add(
        egui::epaint::Shadow {
            offset: [0, 5],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(70),
        }
        .as_shape(rect, r),
    );
    painter.add(theme::gradient(painter.ctx(), rect, r, pal.surface, false));
    painter.rect_stroke(
        rect,
        r,
        Stroke::new(1.0, pal.line),
        egui::StrokeKind::Inside,
    );
}
