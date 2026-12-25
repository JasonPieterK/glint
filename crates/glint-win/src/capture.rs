//! Screen capture with GDI BitBlt, scaled and JPEG-encoded.
//! Not Windows Graphics Capture: BitBlt compiles with no extra crate and
//! honours WDA_EXCLUDEFROMCAPTURE. It cannot read protected video surfaces.
use crate::{Rect, Result, fail};
use image::{ExtendedColorType, RgbaImage, codecs::jpeg::JpegEncoder, imageops::FilterType};
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::BOOL;

// Live voice frame size and JPEG quality.
pub const MAX_SIDE: u32 = 1440;
pub const QUALITY: u8 = 78;
/// Smaller frames for the text agent loop: fewer image tokens. Live voice keeps the sizes above.
pub const AGENT_MAX_SIDE: u32 = 1280;
pub const AGENT_QUALITY: u8 = 70;
pub const CLOSE_UP_QUALITY: u8 = 92;

/// Size that keeps the aspect ratio with the long side at most `max`.
pub fn scaled_size(w: u32, h: u32, max: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max || long == 0 {
        return (w, h);
    }
    let s = |v: u32| ((v as u64 * max as u64 + long as u64 / 2) / long as u64).max(1) as u32;
    (s(w), s(h))
}

/// Monitor rectangles, primary first.
pub fn monitors() -> Vec<Rect> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the &mut Vec passed below; `r` is valid during the callback.
        unsafe {
            let v = &mut *(out.0 as *mut Vec<(bool, Rect)>);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let primary = GetMonitorInfoW(m, &mut mi).as_bool() && mi.dwFlags & 1 != 0;
            let r = *r;
            v.push((
                primary,
                Rect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                },
            ));
        }
        true.into()
    }
    let mut v: Vec<(bool, Rect)> = Vec::new();
    // SAFETY: the callback only touches `v`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|(p, _)| !*p);
    v.into_iter().map(|(_, r)| r).collect()
}

/// Grab a rectangle of the virtual desktop as RGBA.
pub fn grab(r: Rect) -> Result<RgbaImage> {
    copy(r, r.width(), r.height())
}

/// Side of one cell of a glance, in screen pixels.
const CELL: i32 = 32;

/// The mean brightness of each 32 by 32 cell of a rectangle, to see that something changed.
/// Too coarse to read, so it needs no password mask. Never keep or send it.
pub fn glance(r: Rect) -> Option<Vec<u8>> {
    let cells = |side: i32| (side + CELL - 1) / CELL;
    let img = copy(r, cells(r.width()), cells(r.height())).ok()?;
    let gray = |p: &image::Rgba<u8>| ((p[0] as u32 + 2 * p[1] as u32 + p[2] as u32) / 4) as u8;
    Some(img.pixels().map(gray).collect())
}

/// Copy a screen rectangle to an image of `w` by `h` pixels.
fn copy(r: Rect, w: i32, h: i32) -> Result<RgbaImage> {
    if w <= 0 || h <= 0 {
        return Err(fail("empty capture rect"));
    }
    // SAFETY: every GDI object is released on every path before returning.
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(dc, bmp.into());
        let copied = if (w, h) == (r.width(), r.height()) {
            BitBlt(
                dc,
                0,
                0,
                w,
                h,
                Some(screen),
                r.left,
                r.top,
                SRCCOPY | CAPTUREBLT,
            )
        } else {
            // HALFTONE takes the mean of the pixels it joins
            SetStretchBltMode(dc, HALFTONE);
            StretchBlt(
                dc,
                0,
                0,
                w,
                h,
                Some(screen),
                r.left,
                r.top,
                r.width(),
                r.height(),
                SRCCOPY | CAPTUREBLT,
            )
            .ok()
        };
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            dc,
            bmp,
            0,
            h as u32,
            Some(px.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        copied?;
        if lines == 0 {
            return Err(fail("GetDIBits failed"));
        }
        for p in px.as_chunks_mut::<4>().0 {
            p.swap(0, 2); // BGRA to RGBA
            p[3] = 255;
        }
        RgbaImage::from_raw(w as u32, h as u32, px).ok_or_else(|| fail("bad buffer"))
    }
}

/// Paint screen-coordinate rectangles black on an image whose top-left sits at `origin`.
pub fn black_out(img: &mut RgbaImage, origin: Rect, rects: &[Rect]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    for r in rects {
        // 2 px margin so antialiased edges of the field do not leak
        let (x0, x1) = (
            (r.left - origin.left - 2).clamp(0, w),
            (r.right - origin.left + 2).clamp(0, w),
        );
        let (y0, y1) = (
            (r.top - origin.top - 2).clamp(0, h),
            (r.bottom - origin.top + 2).clamp(0, h),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                img.put_pixel(x as u32, y as u32, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
}

/// Encode as JPEG after scaling the long side to at most `max_side`.
pub fn encode_jpeg(img: &RgbaImage, max_side: u32, quality: u8) -> Result<Vec<u8>> {
    let (w, h) = scaled_size(img.width(), img.height(), max_side);
    let mut rgb = image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y);
        image::Rgb([p[0], p[1], p[2]])
    });
    if (w, h) != img.dimensions() {
        rgb = image::imageops::resize(&rgb, w, h, FilterType::Triangle);
    }
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .encode(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)
        .map_err(|_| fail("jpeg encode failed"))?;
    Ok(out)
}

fn masked(r: Rect) -> Result<RgbaImage> {
    crate::uia::grab_masked(&crate::uia::Uia::new()?, r)
}

/// Capture monitor `index` (0 is the primary) at the agent size.
pub fn capture_monitor(index: usize) -> Result<Vec<u8>> {
    let r = *monitors()
        .get(index)
        .ok_or_else(|| fail("no such monitor"))?;
    encode_jpeg(&masked(r)?, AGENT_MAX_SIDE, AGENT_QUALITY)
}

/// Capture one screen region (physical pixels) as a close-up, JPEG quality 92.
pub fn capture_crop(r: Rect) -> Result<Vec<u8>> {
    encode_jpeg(&masked(r)?, MAX_SIDE, CLOSE_UP_QUALITY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blacks_out_inside_only() {
        let mut img = RgbaImage::from_pixel(20, 20, image::Rgba([255, 255, 255, 255]));
        let origin = Rect {
            left: 100,
            top: 100,
            right: 120,
            bottom: 120,
        };
        black_out(
            &mut img,
            origin,
            &[
                Rect {
                    left: 105,
                    top: 105,
                    right: 110,
                    bottom: 110,
                },
                Rect {
                    left: 500,
                    top: 500,
                    right: 600,
                    bottom: 600,
                },
            ],
        );
        assert_eq!(img.get_pixel(7, 7).0, [0, 0, 0, 255]);
        assert_eq!(img.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(img.get_pixel(19, 19).0, [255, 255, 255, 255]);
    }

    #[test]
    fn scales() {
        assert_eq!(scaled_size(2880, 1620, 1440), (1440, 810));
        assert_eq!(scaled_size(1000, 500, 1440), (1000, 500));
        assert_eq!(scaled_size(1000, 3000, 1440), (480, 1440));
    }
}
