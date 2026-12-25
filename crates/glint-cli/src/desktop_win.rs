//! Minimal `Desktop` for the CLI on glint-win. glint-app had no shared one when this was written.
//! No overlay here: badges and pointer labels do nothing. With `dry` set, input is logged and skipped.
use glint_core::desktop::{Badge, Button, Control, DResult, Desktop, Dir, Found, Rect, WindowInfo};
use glint_win::{apps, capture, input, uia::Uia};
use std::cell::RefCell;

thread_local! {
    // Uia is not Send. The CLI drives the agent on one thread, so one per thread is enough.
    static UIA: RefCell<Option<Uia>> = const { RefCell::new(None) };
}

/// Drop the UIA session now. Left to the thread-local destructor, COM release can hang the exit.
pub fn release() {
    UIA.with(|cell| cell.borrow_mut().take());
}

pub struct WinDesktop {
    pub dry: bool,
}

fn e(err: glint_win::Error) -> String {
    err.message()
}

fn rect(r: glint_win::Rect) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn win_rect(r: Rect) -> glint_win::Rect {
    glint_win::Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn with_uia<T>(f: impl FnOnce(&mut Uia) -> glint_win::Result<T>) -> DResult<T> {
    UIA.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(Uia::new().map_err(e)?);
        }
        f(slot.as_mut().expect("set above")).map_err(e)
    })
}

impl WinDesktop {
    fn skip(&self, what: String) -> bool {
        if self.dry {
            eprintln!("[dry-run] {what}");
        }
        self.dry
    }
}

impl Desktop for WinDesktop {
    fn winsys(&self) -> Option<&dyn glint_core::cmd_window::WinSys> {
        // A dry run must not move or close a window.
        (!self.dry).then_some(&glint_core::cmd_window::RealWindows as _)
    }
    fn screen_rect(&self, monitor: usize) -> DResult<Rect> {
        capture::monitors()
            .get(monitor)
            .copied()
            .map(rect)
            .ok_or_else(|| "No such monitor.".to_string())
    }
    fn screenshot(&self, monitor: usize) -> DResult<Vec<u8>> {
        capture::capture_monitor(monitor).map_err(e)
    }
    fn glance(&self) -> Option<Vec<u8>> {
        capture::glance(apps::foreground()?.rect)
    }
    fn window_titles(&self) -> Vec<String> {
        apps::list_windows()
            .into_iter()
            .map(|w| format!("{} {}", w.title, w.process_name))
            .collect()
    }
    fn front(&self) -> Option<isize> {
        apps::foreground().map(|w| w.hwnd)
    }
    fn focus(&self, window: isize) {
        glint_win::shell::set_foreground(window);
    }
    fn crop(&self, r: Rect) -> DResult<Vec<u8>> {
        capture::capture_crop(win_rect(r)).map_err(e)
    }
    fn foreground(&self) -> DResult<WindowInfo> {
        let w = apps::foreground().ok_or("No front window.")?;
        Ok(WindowInfo {
            title: w.title,
            app: w.process_name,
            rect: rect(w.rect),
        })
    }
    fn controls(&self) -> DResult<Vec<Control>> {
        let hwnd = apps::foreground().ok_or("No front window.")?.hwnd;
        // reading a hung program would block the agent
        if apps::is_hung(hwnd) {
            return Err("The front program does not answer.".into());
        }
        let nodes = with_uia(|u| u.snapshot(hwnd))?;
        Ok(nodes
            .into_iter()
            .filter(|n| n.is_control)
            .map(|n| Control {
                id: n.id.to_string(),
                name: n.name,
                role: n.role.into(),
                rect: rect(n.rect),
                selected: n.selected,
            })
            .collect())
    }
    fn focused(&self) -> Option<Found> {
        glint_win::uia::focused()
    }
    fn focused_value(&self) -> Option<String> {
        glint_win::uia::focused_value()
    }
    fn element_at(&self, x: i32, y: i32) -> Option<Found> {
        glint_win::uia::element_at(x, y)
    }
    fn invoke(&self, id: &str) -> DResult<()> {
        if self.skip(format!("invoke {id}")) {
            return Ok(());
        }
        let id: usize = id.parse().map_err(|_| "Bad control id.".to_string())?;
        with_uia(|u| u.invoke(id))
    }
    fn point_of(&self, id: &str) -> DResult<Option<(i32, i32)>> {
        if self.dry {
            return Ok(None);
        }
        let id: usize = id.parse().map_err(|_| "Bad control id.".to_string())?;
        with_uia(|u| u.point_of(id)).map(Some)
    }
    fn click(&self, x: i32, y: i32, button: Button, double: bool) -> DResult<()> {
        if self.skip(format!("click {x},{y} {button:?} double={double}")) {
            return Ok(());
        }
        let b = if button == Button::Left {
            input::Button::Left
        } else {
            input::Button::Right
        };
        input::move_to(x, y)
            .and_then(|_| input::click(b, double))
            .map_err(e)
    }
    fn type_text(&self, text: &str) -> DResult<()> {
        if self.skip(format!("type {} characters", text.chars().count())) {
            return Ok(());
        }
        input::type_text(text).map_err(e)
    }
    fn press_key(&self, chord: &str) -> DResult<()> {
        if self.skip(format!("press {chord}")) {
            return Ok(());
        }
        input::press_chord(chord).map_err(|_| format!("Unknown key: {chord}"))
    }
    fn scroll(&self, dir: Dir, amount: i32) -> DResult<()> {
        let sign = match dir {
            Dir::Up => 1,
            Dir::Down => -1,
            _ => return Err("Sideways scroll is not supported in the CLI.".into()),
        };
        if self.skip(format!("scroll {} {amount}", dir.as_str())) {
            return Ok(());
        }
        let w = apps::foreground().ok_or("No front window.")?;
        input::scroll_window(w.rect, false, sign * amount).map_err(e)
    }
    fn is_app(&self, name: &str) -> bool {
        apps::is_app(name)
    }
    fn open_app(&self, name: &str) -> DResult<()> {
        if self.skip(format!("open {name}")) {
            return Ok(());
        }
        apps::launch_app(name).map_err(e)
    }
    fn open_url(&self, url: &str) -> DResult<()> {
        // Anything but http(s) could start a program through the shell.
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("Only http and https addresses can be opened.".into());
        }
        if self.skip(format!("open {url}")) {
            return Ok(());
        }
        apps::launch_app(url).map_err(e)
    }
    fn powershell(&self, line: &str) -> DResult<String> {
        if self.skip(format!("powershell {line}")) {
            return Ok(String::new());
        }
        glint_win::ps::run(line).map_err(e)
    }
    fn open_url_in(&self, browser: &str, url: &str) -> DResult<()> {
        if self.skip(format!("open {url} in {browser}")) {
            return Ok(());
        }
        apps::open_url_in(browser, url).map_err(e)
    }
    fn user_active_since(&self, ms: u64) -> bool {
        input::user_active_since(ms.min(u32::MAX as u64) as u32)
    }
    fn show_badges(&self, _: Vec<Badge>) -> DResult<()> {
        Ok(())
    }
    fn hide_badges(&self) {}
    fn point_at(&self, x: i32, y: i32, label: &str) -> DResult<()> {
        eprintln!("point at {x},{y} {label}");
        Ok(())
    }
    fn record_screen(&self, _: bool) -> DResult<()> {
        Err("Screen recording needs the Glint app.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dry_run_has_no_window_commands() {
        assert!(WinDesktop { dry: true }.winsys().is_none());
        assert!(WinDesktop { dry: false }.winsys().is_some());
    }
}
