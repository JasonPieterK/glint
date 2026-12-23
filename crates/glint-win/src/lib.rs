//! Windows APIs: input, UI Automation, capture, hotkey, DPI.
//! Every function here talks to the real OS. Pure helpers carry the unit tests.

pub mod apps;
pub mod capture;
pub mod clipboard;
pub mod folders;
pub mod hotkey;
pub mod input;
pub mod job;
pub mod keyboard;
pub mod observe;
pub mod programs;
pub mod ps;
pub mod shell;
pub mod sys_audio;
pub mod sys_ops;
pub mod sys_settings;
pub mod uia;
pub mod window;
pub mod winman;

pub use image::RgbaImage;
pub use windows::core::{Error, Result};

/// Screen rectangle in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    /// Center point.
    pub fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

pub(crate) fn fail(msg: &str) -> Error {
    Error::new(windows::Win32::Foundation::E_FAIL, msg)
}

/// One typo apart: a letter added, dropped, changed or swapped. Two for long names.
/// Short words and a wrong first letter never count, so "sword" is not "word".
pub fn near(a: &str, b: &str) -> bool {
    let join = |s: &str| -> Vec<char> {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    };
    let (a, b) = (join(a), join(b));
    let max = if a.len() >= 10 { 2 } else { 1 };
    if a.len() < 5 || a.first() != b.first() || a.len().abs_diff(b.len()) > max {
        return false;
    }
    // Edit distance with swaps.
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            d[i][j] = if i == 0 || j == 0 {
                i + j
            } else {
                let cost = usize::from(a[i - 1] != b[j - 1]);
                let mut best = (d[i - 1][j] + 1)
                    .min(d[i][j - 1] + 1)
                    .min(d[i - 1][j - 1] + cost);
                if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                    best = best.min(d[i - 2][j - 2] + 1);
                }
                best
            };
        }
    }
    d[a.len()][b.len()] <= max
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_math() {
        let r = Rect {
            left: 10,
            top: 20,
            right: 30,
            bottom: 60,
        };
        assert_eq!((r.width(), r.height(), r.center()), (20, 40, (20, 40)));
    }
}
