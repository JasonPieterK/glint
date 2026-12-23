//! Find text on screen. The trait is portable; the implementation is Windows.Media.Ocr.
use crate::target::words;
use glint_win::{Rect, RgbaImage};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

/// Locate text in an image.
pub trait Ocr {
    /// Rectangles (image pixels) of each place `text` appears.
    fn find_text(&self, image: &RgbaImage, text: &str) -> Vec<Rect>;
}

/// Built-in Windows OCR. Uses the languages of the user profile.
pub struct WindowsOcr {
    engine: OcrEngine,
}

impl WindowsOcr {
    /// Fails if no OCR language pack is installed.
    pub fn new() -> windows::core::Result<Self> {
        Ok(Self {
            engine: OcrEngine::TryCreateFromUserProfileLanguages()?,
        })
    }

    /// All the text, one line per recognized line.
    pub fn text(&self, image: &RgbaImage) -> windows::core::Result<String> {
        let lines = self.words(image)?;
        let lines = lines.iter().map(|l| {
            let words: Vec<&str> = l.iter().map(|(w, _)| w.as_str()).collect();
            words.join(" ")
        });
        Ok(lines.collect::<Vec<_>>().join("\n"))
    }

    fn words(&self, image: &RgbaImage) -> windows::core::Result<Vec<Vec<(String, Rect)>>> {
        let bgra: Vec<u8> = image
            .pixels()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let writer = DataWriter::new()?;
        writer.WriteBytes(&bgra)?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            image.width() as i32,
            image.height() as i32,
        )?;
        let result = self.engine.RecognizeAsync(&bitmap)?.join()?;
        let mut lines = Vec::new();
        for line in result.Lines()? {
            let mut row = Vec::new();
            for w in line.Words()? {
                let r = w.BoundingRect()?;
                let rect = Rect {
                    left: r.X as i32,
                    top: r.Y as i32,
                    right: (r.X + r.Width) as i32,
                    bottom: (r.Y + r.Height) as i32,
                };
                row.push((w.Text()?.to_string_lossy(), rect));
            }
            lines.push(row);
        }
        Ok(lines)
    }
}

impl Ocr for WindowsOcr {
    fn find_text(&self, image: &RgbaImage, text: &str) -> Vec<Rect> {
        match self.words(image) {
            Ok(lines) => lines.iter().flat_map(|l| match_line(l, text)).collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// Find runs of consecutive words equal to the target words. Returns the union rect of each run.
pub fn match_line(line: &[(String, Rect)], text: &str) -> Vec<Rect> {
    let want = words(text);
    if want.is_empty() {
        return Vec::new();
    }
    let have: Vec<Vec<String>> = line.iter().map(|(w, _)| words(w)).collect();
    // A recognized word may hold punctuation that splits it; compare the flat sequence.
    let mut flat: Vec<(&str, usize)> = Vec::new();
    for (i, parts) in have.iter().enumerate() {
        flat.extend(parts.iter().map(|p| (p.as_str(), i)));
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + want.len() <= flat.len() {
        if flat[i..i + want.len()]
            .iter()
            .zip(&want)
            .all(|((a, _), b)| *a == b)
        {
            let (first, last) = (flat[i].1, flat[i + want.len() - 1].1);
            let rects = line[first..=last].iter().map(|(_, r)| *r);
            out.push(
                rects
                    .reduce(|a, b| Rect {
                        left: a.left.min(b.left),
                        top: a.top.min(b.top),
                        right: a.right.max(b.right),
                        bottom: a.bottom.max(b.bottom),
                    })
                    .unwrap(),
            );
            i += want.len();
        } else {
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, l: i32) -> (String, Rect) {
        (
            t.into(),
            Rect {
                left: l,
                top: 0,
                right: l + 40,
                bottom: 10,
            },
        )
    }

    #[test]
    fn matches_phrase() {
        let line = [w("Click", 0), w("Save", 50), w("As,", 100), w("now", 150)];
        let hit = match_line(&line, "save as");
        assert_eq!(
            hit,
            vec![Rect {
                left: 50,
                top: 0,
                right: 140,
                bottom: 10
            }]
        );
        assert!(match_line(&line, "open").is_empty());
    }
}
