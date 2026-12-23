//! Screen capture and OCR for `glint_core::cmd_tools::screen`.
use glint_core::cmd_tools::screen::Source;
use glint_core::desktop::Rect;
use glint_vision::ocr::WindowsOcr;
use glint_win::RgbaImage;

/// The area of the screen with every password field blacked out.
fn grab(r: Rect) -> Result<RgbaImage, String> {
    let area = glint_win::Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    };
    let uia = glint_win::uia::Uia::new().map_err(|e| e.message())?;
    glint_win::uia::grab_masked(&uia, area).map_err(|e| e.message())
}

pub fn ocr(source: &Source) -> Result<String, String> {
    let image = match source {
        Source::Area(r) => grab(*r)?,
        Source::Picture(p) => image::open(p)
            .map_err(|e| format!("Cannot open the picture: {e}"))?
            .to_rgba8(),
    };
    WindowsOcr::new()
        .and_then(|o| o.text(&image))
        .map_err(|e| format!("Windows OCR failed: {}", e.message()))
}

pub fn window_png(area: Rect) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    grab(area)?
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("Cannot make the picture: {e}"))?;
    Ok(out.into_inner())
}
