//! Everything that touches the screen or the input. glint-app implements `Desktop` with glint-win.
use serde::{Deserialize, Serialize};

pub type DResult<T> = Result<T, String>;

/// What `focused` and `element_at` find.
pub use glint_win::uia::Found;
/// `invoke` and `point_of` fail with this when a mouse click would land on something else.
pub use glint_win::uia::NOT_CLICKED;

/// Rectangle in physical screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
    pub fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// The window in front.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowInfo {
    pub title: String,
    /// Program name, for example `chrome.exe`.
    pub app: String,
    pub rect: Rect,
}

/// One UI Automation control.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub id: String,
    pub name: String,
    pub role: String,
    pub rect: Rect,
    /// Native selected state of tabs and radio buttons. None when unknown.
    pub selected: Option<bool>,
}

/// A number drawn on the overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub number: u32,
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub fn as_str(self) -> &'static str {
        match self {
            Dir::Up => "up",
            Dir::Down => "down",
            Dir::Left => "left",
            Dir::Right => "right",
        }
    }
    pub fn parse(s: &str) -> Option<Dir> {
        match s {
            "up" => Some(Dir::Up),
            "down" => Some(Dir::Down),
            "left" => Some(Dir::Left),
            "right" => Some(Dir::Right),
            _ => None,
        }
    }
}

/// A picture on its way. Drop it when it is not needed.
pub type Shot<'a> = Box<dyn FnOnce() -> DResult<Vec<u8>> + Send + 'a>;

/// The error of a desktop that has no instant system commands.
pub const NO_SYSTEM: &str = "This desktop cannot run system commands.";

pub trait Desktop: Send + Sync {
    /// Monitor bounds in virtual-screen pixels. Every x,y in this trait uses the same space.
    fn screen_rect(&self, monitor: usize) -> DResult<Rect>;
    /// JPEG of a whole monitor.
    fn screenshot(&self, monitor: usize) -> DResult<Vec<u8>>;
    /// The frame for the text agent. Override to send fewer pixels than `screenshot`.
    fn agent_screenshot(&self, monitor: usize) -> DResult<Vec<u8>> {
        self.screenshot(monitor)
    }
    /// Begin `agent_screenshot`. Override to take the picture while the caller does other work.
    fn start_shot(&self, monitor: usize) -> Shot<'_> {
        Box::new(move || self.agent_screenshot(monitor))
    }
    /// JPEG of a part of the screen.
    fn crop(&self, rect: Rect) -> DResult<Vec<u8>>;
    fn foreground(&self) -> DResult<WindowInfo>;
    /// False for a greyed out control.
    fn enabled(&self, _id: &str) -> bool {
        true
    }
    /// Current value of a control. Used only here to check an action. Never sent to a model.
    fn value(&self, _id: &str) -> Option<String> {
        None
    }
    /// The element with the keyboard. None when it cannot be read in a short time.
    fn focused(&self) -> Option<Found> {
        None
    }
    /// Text of the field with the keyboard. Used only here to check typing. Never sent to a model.
    fn focused_value(&self) -> Option<String> {
        None
    }
    /// The element under a screen point. None when it cannot be read in a short time.
    fn element_at(&self, _x: i32, _y: i32) -> Option<Found> {
        None
    }
    /// A fingerprint of the pixels in a rectangle, to see whether an action changed them.
    fn pixels(&self, _rect: Rect) -> Option<u64> {
        None
    }
    /// A coarse gray picture of the front window, cheap enough to poll. Compared only, never kept
    /// or sent. None when this desktop has no pixels.
    fn glance(&self) -> Option<Vec<u8>> {
        None
    }
    /// Main color of a rectangle, as red, green, blue.
    fn color(&self, _rect: Rect) -> Option<(u8, u8, u8)> {
        None
    }
    /// Where `text` is written in the front window (OCR), for programs that expose no controls.
    fn find_text(&self, _text: &str) -> Vec<Rect> {
        Vec::new()
    }
    /// Title and program of every open window.
    fn window_titles(&self) -> Vec<String> {
        self.foreground()
            .map(|w| vec![format!("{} {}", w.title, w.app)])
            .unwrap_or_default()
    }
    /// Controls of the front window. The badge number of a control is its index plus one.
    fn controls(&self) -> DResult<Vec<Control>>;
    /// Invoke a control without moving the mouse. Err means "use a mouse click instead".
    fn invoke(&self, id: &str) -> DResult<()>;
    /// A checked point for a mouse click on this control. None means: use the listed rectangle.
    fn point_of(&self, _id: &str) -> DResult<Option<(i32, i32)>> {
        Ok(None)
    }
    fn click(&self, x: i32, y: i32, button: Button, double: bool) -> DResult<()>;
    fn type_text(&self, text: &str) -> DResult<()>;
    /// A chord such as `ctrl+l` or `enter`.
    fn press_key(&self, chord: &str) -> DResult<()>;
    fn scroll(&self, dir: Dir, amount: i32) -> DResult<()>;
    fn open_app(&self, name: &str) -> DResult<()>;
    fn open_url(&self, url: &str) -> DResult<()>;
    /// An address in the named browser. A fake desktop has only one.
    fn open_url_in(&self, _browser: &str, url: &str) -> DResult<()> {
        self.open_url(url)
    }
    /// The window list, for window commands.
    fn winsys(&self) -> Option<&dyn crate::cmd_window::WinSys> {
        None
    }
    /// Run one PowerShell line without elevation. Gives its output.
    fn powershell(&self, _line: &str) -> DResult<String> {
        Err("System commands are not available here.".into())
    }
    /// True when `name` is the full name of an installed app.
    fn is_app(&self, _name: &str) -> bool {
        false
    }
    /// True when the user pressed a key in the last `ms` milliseconds. Mouse moves do not count.
    fn user_active_since(&self, ms: u64) -> bool;
    /// True when the user used the keyboard or the mouse in the last `ms` milliseconds.
    fn user_input_since(&self, ms: u64) -> bool {
        self.user_active_since(ms)
    }
    /// The front window, for `focus`.
    fn front(&self) -> Option<isize> {
        None
    }
    /// Give a window from `front` the keyboard again.
    fn focus(&self, _window: isize) {}
    /// One line of step times for the action log. It holds no text of the user.
    fn timing(&self, _line: &str) {}
    /// Run an instant system command. Only a real desktop does it.
    fn system(&self, _cmd: &crate::cmd_system::SysCmd) -> DResult<String> {
        Err(NO_SYSTEM.into())
    }
    fn show_badges(&self, badges: Vec<Badge>) -> DResult<()>;
    fn hide_badges(&self);
    /// Move the overlay pointer to a point and show a label.
    fn point_at(&self, x: i32, y: i32, label: &str) -> DResult<()>;
    fn record_screen(&self, start: bool) -> DResult<()>;
}

#[cfg(test)]
pub(crate) mod mock {
    use super::*;
    use std::sync::Mutex;

    /// Logs every call. Screen is 1000x1000 so normalized and pixel positions match.
    #[derive(Default)]
    pub struct MockDesktop {
        pub log: Mutex<Vec<String>>,
        pub controls: Vec<Control>,
        /// The screen reacts to every action, so a verified click passes.
        pub reacts: bool,
        pub looks: std::sync::atomic::AtomicU64,
        /// The program in front. Empty means `notepad.exe`.
        pub app: String,
        pub title: String,
        /// What has the keyboard and what is under every point.
        pub on: Option<Found>,
    }

    impl MockDesktop {
        fn note(&self, s: String) {
            self.log.lock().unwrap().push(s);
        }
        pub fn calls(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    impl Desktop for MockDesktop {
        fn pixels(&self, _: Rect) -> Option<u64> {
            let n = self
                .looks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.reacts.then_some(n)
        }
        fn focused(&self) -> Option<Found> {
            self.on.clone()
        }
        fn element_at(&self, _: i32, _: i32) -> Option<Found> {
            self.on.clone()
        }
        fn screen_rect(&self, _: usize) -> DResult<Rect> {
            Ok(Rect {
                left: 0,
                top: 0,
                right: 1000,
                bottom: 1000,
            })
        }
        fn screenshot(&self, _: usize) -> DResult<Vec<u8>> {
            Ok(vec![0xff, 0xd8])
        }
        fn crop(&self, r: Rect) -> DResult<Vec<u8>> {
            self.note(format!("crop {} {}", r.left, r.top));
            Ok(vec![0xff, 0xd8])
        }
        fn foreground(&self) -> DResult<WindowInfo> {
            Ok(WindowInfo {
                app: match self.app.as_str() {
                    "" => "notepad.exe".into(),
                    app => app.into(),
                },
                title: self.title.clone(),
                ..Default::default()
            })
        }
        fn controls(&self) -> DResult<Vec<Control>> {
            Ok(self.controls.clone())
        }
        fn invoke(&self, id: &str) -> DResult<()> {
            self.note(format!("invoke {id}"));
            Ok(())
        }
        fn click(&self, x: i32, y: i32, b: Button, d: bool) -> DResult<()> {
            self.note(format!("click {x},{y} {b:?} {d}"));
            Ok(())
        }
        fn type_text(&self, t: &str) -> DResult<()> {
            self.note(format!("type {t}"));
            Ok(())
        }
        fn press_key(&self, c: &str) -> DResult<()> {
            self.note(format!("press {c}"));
            Ok(())
        }
        fn scroll(&self, d: Dir, a: i32) -> DResult<()> {
            self.note(format!("scroll {} {a}", d.as_str()));
            Ok(())
        }
        fn open_app(&self, n: &str) -> DResult<()> {
            self.note(format!("open {n}"));
            Ok(())
        }
        fn powershell(&self, s: &str) -> DResult<String> {
            self.note(format!("powershell {s}"));
            Ok("fake output".into())
        }
        fn open_url(&self, u: &str) -> DResult<()> {
            self.note(format!("url {u}"));
            Ok(())
        }
        fn user_active_since(&self, _: u64) -> bool {
            false
        }
        fn system(&self, c: &crate::cmd_system::SysCmd) -> DResult<String> {
            self.note(format!("system {}", c.line()));
            Ok("Done.".into())
        }
        fn show_badges(&self, b: Vec<Badge>) -> DResult<()> {
            self.note(format!("badges {}", b.len()));
            Ok(())
        }
        fn hide_badges(&self) {
            self.note("hide".into());
        }
        fn point_at(&self, x: i32, y: i32, l: &str) -> DResult<()> {
            self.note(format!("point {x},{y} {l}"));
            Ok(())
        }
        fn record_screen(&self, s: bool) -> DResult<()> {
            self.note(format!("record {s}"));
            Ok(())
        }
    }
}
