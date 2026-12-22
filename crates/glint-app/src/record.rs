//! Screen recording to an animated GIF at about 10 fps.
//! shortcut: GIF, not MP4 or WebM. No pure-Rust video encoder is practical here; switch to an ffmpeg-free H.264 crate when one fits.
use glint_core::desktop::Rect;
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, imageops::FilterType};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::System::SystemInformation::GetLocalTime;

const FRAME_MS: u64 = 100;
const MAX_WIDTH: u32 = 960;
const MAX_SECS: u64 = 180;

pub struct Recording {
    stop: Arc<AtomicBool>,
    pub path: PathBuf,
    worker: std::thread::JoinHandle<()>,
}

pub fn file_stamp(y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16) -> String {
    format!("Glint-{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}.gif")
}

/// shortcut: `%USERPROFILE%\Videos`, not the known-folder API. Wrong only if the user moved Videos.
fn target_path() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE").ok_or("No user folder.")?;
    let dir = PathBuf::from(home).join("Videos").join("Glint");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    // SAFETY: GetLocalTime has no preconditions.
    let t = unsafe { GetLocalTime() };
    Ok(dir.join(file_stamp(
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond,
    )))
}

pub fn start(area: Rect) -> Result<Recording, String> {
    let path = target_path()?;
    let file =
        std::fs::File::create(&path).map_err(|e| format!("Cannot create the video file: {e}"))?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let r = glint_win::Rect {
        left: area.left,
        top: area.top,
        right: area.right,
        bottom: area.bottom,
    };
    let worker = std::thread::spawn(move || {
        let mut enc = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 20);
        let _ = enc.set_repeat(Repeat::Infinite);
        let began = Instant::now();
        // Each frame is written when the next one arrives, so its delay is the real gap.
        let mut pending: Option<(image::RgbaImage, Instant)> = None;
        while !flag.load(Ordering::SeqCst) && began.elapsed() < Duration::from_secs(MAX_SECS) {
            let tick = Instant::now();
            // a frame that cannot be checked for password fields is left out
            if let Ok(img) = crate::desktop::grab_masked(r) {
                let img = shrink(img);
                if let Some((prev, at)) = pending.replace((img, tick)) {
                    let ms = at.elapsed().as_millis().max(20) as u32;
                    let _ = enc.encode_frame(Frame::from_parts(
                        prev,
                        0,
                        0,
                        Delay::from_numer_denom_ms(ms, 1),
                    ));
                }
            }
            if let Some(rest) = Duration::from_millis(FRAME_MS).checked_sub(tick.elapsed()) {
                std::thread::sleep(rest);
            }
        }
        if let Some((last, _)) = pending {
            let _ = enc.encode_frame(Frame::from_parts(
                last,
                0,
                0,
                Delay::from_numer_denom_ms(FRAME_MS as u32, 1),
            ));
        }
    });
    Ok(Recording { stop, path, worker })
}

impl Recording {
    /// Finish the file and return its path.
    pub fn stop(self) -> PathBuf {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.worker.join();
        self.path
    }
}

fn shrink(img: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w <= MAX_WIDTH {
        return img;
    }
    image::imageops::resize(
        &img,
        MAX_WIDTH,
        (h * MAX_WIDTH / w).max(1),
        FilterType::Triangle,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_pads() {
        assert_eq!(file_stamp(2026, 3, 9, 7, 5, 1), "Glint-20260309-070501.gif");
    }

    #[test]
    fn shrinks_wide_frames_only() {
        assert_eq!(
            shrink(image::RgbaImage::new(1920, 1080)).dimensions(),
            (960, 540)
        );
        assert_eq!(
            shrink(image::RgbaImage::new(800, 600)).dimensions(),
            (800, 600)
        );
    }
}
