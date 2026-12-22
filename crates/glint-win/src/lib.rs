//! Windows APIs: input, UI Automation, capture, hotkey, DPI.
//! Every function here talks to the real OS. Pure helpers carry the unit tests.

pub mod apps;
pub mod capture;
pub mod hotkey;
pub mod input;
pub mod job;
pub mod keyboard;
pub mod shell;
pub mod uia;
pub mod window;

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
