//! The app's `Desktop`: glint-win plus the overlay, password masking, saved secrets and the action log.
use crate::actionlog::ActionLog;
use crate::apis::OverlayApi;
use crate::overlay::Overlay;
use crate::winhost::{SharedConfig, lock};
use glint_core::commands::Command;
use glint_core::desktop::{
    Badge, Button, Control, DResult, Desktop, Dir, Found, Rect, Shot, WindowInfo,
};
use glint_core::errors::GlintError;
use glint_core::safety::{Risk, classify, classify_name};
use glint_win::{apps, capture, input, keyboard, uia::Uia};
use std::cell::RefCell;
use std::sync::atomic::AtomicIsize;
use std::sync::{Arc, Mutex};

/// The process of the quick settings and notification flyouts.
pub fn is_flyout(app: &str) -> bool {
    app.eq_ignore_ascii_case("ShellHost.exe")
}

/// Close a flyout that holds the focus. False when it is still in front.
fn leave_flyout(front: impl Fn() -> String, close: impl FnOnce()) -> bool {
    if !is_flyout(&front()) {
        return true;
    }
    close();
    !is_flyout(&front())
}

thread_local! {
    // Uia is not Send; each worker thread gets its own.
    static UIA: RefCell<Option<Uia>> = const { RefCell::new(None) };
}

pub struct AppDesktop {
    pub overlay: Arc<Overlay>,
    cfg: SharedConfig,
    log: ActionLog,
    /// Last front window that is not Glint. Actions go there.
    pub target: AtomicIsize,
    /// Controls of the last snapshot, so `invoke` can name one without a new walk.
    seen: Mutex<Vec<Control>>,
    /// Ids of the greyed out controls of that snapshot.
    disabled: Mutex<Vec<String>>,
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

/// Monitor `i`, or the primary one when it was unplugged.
fn monitor(i: usize) -> DResult<glint_win::Rect> {
    let all = capture::monitors();
    all.get(i)
        .or(all.first())
        .copied()
        .ok_or_else(|| "No monitor.".to_string())
}

/// The most frequent color, in steps of 32 per channel. A button's fill outweighs its label.
fn main_color(img: &image::RgbaImage) -> Option<(u8, u8, u8)> {
    let mut count = std::collections::HashMap::new();
    for p in img.pixels() {
        *count
            .entry([p[0] >> 5, p[1] >> 5, p[2] >> 5])
            .or_insert(0u32) += 1;
    }
    let [r, g, b] = count.into_iter().max_by_key(|e| e.1)?.0;
    let mid = |c: u8| (c << 5) | 16;
    Some((mid(r), mid(g), mid(b)))
}

/// A screen grab with every password field blacked out. All app captures go through here.
pub fn grab_masked(area: glint_win::Rect) -> DResult<image::RgbaImage> {
    with_uia(|u| glint_win::uia::grab_masked(u, area))
        .map_err(|err| format!("Cannot check for password fields: {err}"))
}

impl AppDesktop {
    pub fn new(cfg: SharedConfig, overlay: Arc<Overlay>) -> Self {
        Self {
            overlay,
            cfg,
            log: ActionLog::new(),
            target: AtomicIsize::new(0),
            seen: Mutex::default(),
            disabled: Mutex::default(),
        }
    }

    /// Escape, then back to the window the user was in (`target` never holds a flyout).
    fn close_flyout(&self) -> bool {
        let front = || {
            apps::foreground()
                .map(|w| w.process_name)
                .unwrap_or_default()
        };
        leave_flyout(front, || {
            let pause = std::time::Duration::from_millis(200);
            let _ = input::press_chord("escape");
            std::thread::sleep(pause);
            let target = self.target.load(std::sync::atomic::Ordering::Relaxed);
            if target != 0 {
                glint_win::shell::set_foreground(target);
                std::thread::sleep(pause);
            }
        })
    }

    fn shot(&self, area: glint_win::Rect, max_side: u32, quality: u8) -> DResult<Vec<u8>> {
        let img = grab_masked(area)?;
        capture::encode_jpeg(&img, max_side, quality).map_err(e)
    }

    /// Send the pointer and a ring to the target. The overlay draws them on its own thread and
    /// keeps the pointer there, so the click does not wait.
    fn aim(&self, x: i32, y: i32) {
        self.overlay.cursor_to(x, y);
        self.overlay.tap(x, y);
    }

    /// One log line per task with the model tokens it used.
    pub fn log_tokens(&self, t: glint_core::agent::Tokens, tiers: &[&str], provider: &str) {
        let kind = if t.estimated { "estimated" } else { "reported" };
        self.log.action(
            &format!(
                "tokens in={} out={} {kind} provider={provider} tiers={}",
                t.input,
                t.output,
                tiers.join(",")
            ),
            "",
            "Other",
            "",
            "ok",
        );
    }

    /// Log one action. `what` holds secrets as placeholders only.
    fn logged(&self, what: &str, risk: Risk, result: DResult<()>) -> DResult<()> {
        let window = apps::foreground()
            .map(|w| w.process_name)
            .unwrap_or_default();
        let mode = if lock(&self.cfg).autonomous {
            "auto"
        } else {
            "ask"
        };
        let outcome = result.as_ref().err().map_or("ok".into(), |e| {
            format!("{} {e}", GlintError::from(e.as_str()).id())
        });
        self.log
            .action(what, &window, &format!("{risk:?}"), mode, &outcome);
        result
    }
}

impl Desktop for AppDesktop {
    fn screen_rect(&self, monitor: usize) -> DResult<Rect> {
        self::monitor(monitor).map(rect)
    }
    fn screenshot(&self, monitor: usize) -> DResult<Vec<u8>> {
        let area = self::monitor(monitor)?;
        self.shot(area, capture::MAX_SIDE, capture::QUALITY)
    }
    fn agent_screenshot(&self, monitor: usize) -> DResult<Vec<u8>> {
        let area = self::monitor(monitor)?;
        self.shot(area, capture::AGENT_MAX_SIDE, capture::AGENT_QUALITY)
    }
    fn start_shot(&self, monitor: usize) -> Shot<'_> {
        let area = self::monitor(monitor);
        let taken = std::thread::spawn(move || {
            let img = grab_masked(area?)?;
            capture::encode_jpeg(&img, capture::AGENT_MAX_SIDE, capture::AGENT_QUALITY).map_err(e)
        });
        Box::new(move || {
            taken
                .join()
                .unwrap_or_else(|_| Err("The screen capture failed.".into()))
        })
    }
    fn crop(&self, r: Rect) -> DResult<Vec<u8>> {
        self.overlay.circle(r);
        self.shot(win_rect(r), capture::MAX_SIDE, capture::CLOSE_UP_QUALITY)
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
        *self.disabled.lock().unwrap_or_else(|e| e.into_inner()) = nodes
            .iter()
            .filter(|n| !n.enabled)
            .map(|n| n.id.to_string())
            .collect();
        let found: Vec<Control> = nodes
            .into_iter()
            .filter(|n| n.is_control)
            .map(|n| Control {
                id: n.id.to_string(),
                name: n.name,
                role: n.role.into(),
                rect: rect(n.rect),
                selected: n.selected,
            })
            .collect();
        *self.seen.lock().unwrap_or_else(|e| e.into_inner()) = found.clone();
        Ok(found)
    }
    fn enabled(&self, id: &str) -> bool {
        let off = self.disabled.lock().unwrap_or_else(|e| e.into_inner());
        !off.iter().any(|d| d == id)
    }
    fn value(&self, id: &str) -> Option<String> {
        let n: usize = id.parse().ok()?;
        with_uia(|u| Ok(u.value(n))).ok().flatten()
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
    // Only hashed or averaged here, never kept or sent, so no password mask walk is needed.
    // Glint's own windows are left out of captures.
    fn pixels(&self, r: Rect) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        let img = capture::grab(win_rect(r)).ok()?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        img.as_raw().hash(&mut h);
        Some(h.finish())
    }
    fn glance(&self) -> Option<Vec<u8>> {
        capture::glance(apps::foreground()?.rect)
    }
    fn color(&self, r: Rect) -> Option<(u8, u8, u8)> {
        main_color(&capture::grab(win_rect(r)).ok()?)
    }
    fn find_text(&self, text: &str) -> Vec<Rect> {
        use glint_vision::ocr::{Ocr, WindowsOcr};
        let Some(w) = apps::foreground() else {
            return Vec::new();
        };
        let (Ok(ocr), Ok(img)) = (WindowsOcr::new(), grab_masked(w.rect)) else {
            return Vec::new();
        };
        ocr.find_text(&img, text)
            .into_iter()
            .map(|r| Rect {
                left: r.left + w.rect.left,
                top: r.top + w.rect.top,
                right: r.right + w.rect.left,
                bottom: r.bottom + w.rect.top,
            })
            .collect()
    }
    fn window_titles(&self) -> Vec<String> {
        apps::list_windows()
            .into_iter()
            .map(|w| format!("{} {}", w.title, w.process_name))
            .collect()
    }
    fn point_of(&self, id: &str) -> DResult<Option<(i32, i32)>> {
        let n: usize = id.parse().map_err(|_| "Bad control id.".to_string())?;
        with_uia(|u| u.point_of(n)).map(Some)
    }
    fn invoke(&self, id: &str) -> DResult<()> {
        let n: usize = id.parse().map_err(|_| "Bad control id.".to_string())?;
        // A new snapshot here would cost a full walk and renumber the ids.
        let node = self
            .seen
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|c| c.id == id)
            .cloned();
        let (name, area) = node.map(|c| (c.name, Some(c.rect))).unwrap_or_default();
        if let Some(r) = area {
            self.overlay.highlight(r);
            self.aim((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        }
        let r = with_uia(|u| u.invoke(n));
        self.logged(&format!("click {name}"), classify_name(&name), r)
    }
    fn click(&self, x: i32, y: i32, button: Button, double: bool) -> DResult<()> {
        self.aim(x, y);
        let b = if button == Button::Left {
            input::Button::Left
        } else {
            input::Button::Right
        };
        let r = input::move_to(x, y)
            .and_then(|_| input::click(b, double))
            .map_err(e);
        self.logged(
            &format!("click {x},{y} {button:?} double={double}"),
            Risk::Other,
            r,
        )
    }
    fn type_text(&self, text: &str) -> DResult<()> {
        // The value of a secret exists only between this line and SendInput.
        let r = if self.close_flyout() {
            crate::vault::substitute(text).and_then(|full| input::type_text(&full).map_err(e))
        } else {
            Err("A Windows panel has the focus. I typed nothing.".into())
        };
        let app = apps::foreground()
            .map(|w| w.process_name)
            .unwrap_or_default();
        self.logged(
            &format!("type {text}"),
            classify(&Command::Type(text.into()), None, &app),
            r,
        )
    }
    fn press_key(&self, chord: &str) -> DResult<()> {
        if !chord.starts_with("esc") {
            self.close_flyout();
        }
        let app = apps::foreground()
            .map(|w| w.process_name)
            .unwrap_or_default();
        let r = input::press_chord(chord).map_err(|_| format!("Unknown key: {chord}"));
        self.logged(
            &format!("press {chord}"),
            classify(&Command::Press(chord.into()), None, &app),
            r,
        )
    }
    fn scroll(&self, dir: Dir, amount: i32) -> DResult<()> {
        let (sideways, notches) = match dir {
            Dir::Up => (false, amount),
            Dir::Down => (false, -amount),
            Dir::Left => (true, -amount),
            Dir::Right => (true, amount),
        };
        let r = apps::foreground()
            .ok_or_else(|| "No front window.".to_string())
            .and_then(|w| input::scroll_window(w.rect, sideways, notches).map_err(e));
        self.logged(&format!("scroll {} {amount}", dir.as_str()), Risk::Other, r)
    }
    fn winsys(&self) -> Option<&dyn glint_core::cmd_window::WinSys> {
        Some(&glint_core::cmd_window::RealWindows)
    }
    fn system(&self, cmd: &glint_core::cmd_system::SysCmd) -> DResult<String> {
        use glint_core::cmd_system::{Pc, WinPc};
        let r = WinPc.run(cmd);
        self.close_flyout();
        let logged = r.as_ref().map(drop).map_err(Clone::clone);
        self.logged(&cmd.line(), Risk::Other, logged).and(r)
    }
    fn open_app(&self, name: &str) -> DResult<()> {
        self.close_flyout();
        let r = apps::launch_app(name).map_err(|e| e.message());
        self.logged(&format!("open {name}"), Risk::Other, r)
    }
    fn is_app(&self, name: &str) -> bool {
        apps::is_app(name)
    }
    fn open_url(&self, url: &str) -> DResult<()> {
        // Anything but http(s) could start a program through the shell.
        let r = if url.starts_with("https://") || url.starts_with("http://") {
            apps::launch_app(url).map_err(e)
        } else {
            Err("Only http and https addresses can be opened.".into())
        };
        self.logged(&format!("open {url}"), Risk::Other, r)
    }
    fn powershell(&self, line: &str) -> DResult<String> {
        let r = glint_win::ps::run(line).map_err(e);
        let log = r.as_ref().map(|_| ()).map_err(Clone::clone);
        self.logged(&format!("powershell {line}"), Risk::Run, log)?;
        r
    }
    fn open_url_in(&self, browser: &str, url: &str) -> DResult<()> {
        let r = apps::open_url_in(browser, url).map_err(e);
        self.logged(&format!("open {url} in {browser}"), Risk::Other, r)
    }
    fn user_active_since(&self, ms: u64) -> bool {
        // real key presses only; our own SendInput does not count
        keyboard::last_key_tick().is_some_and(|t| u64::from(keyboard::now().wrapping_sub(t)) < ms)
    }
    fn user_input_since(&self, ms: u64) -> bool {
        input::user_active_since(ms.min(u32::MAX.into()) as u32)
    }
    fn front(&self) -> Option<isize> {
        apps::foreground().map(|w| w.hwnd)
    }
    fn focus(&self, window: isize) {
        glint_win::shell::set_foreground(window);
    }
    fn timing(&self, line: &str) {
        self.log.action(line, "", "Other", "", "ok");
    }
    fn show_badges(&self, badges: Vec<Badge>) -> DResult<()> {
        self.overlay.show_badges(badges);
        Ok(())
    }
    fn hide_badges(&self) {
        self.overlay.hide_badges();
    }
    fn point_at(&self, x: i32, y: i32, label: &str) -> DResult<()> {
        self.overlay.point_at(x, y, label);
        Ok(())
    }
    fn record_screen(&self, start: bool) -> DResult<()> {
        let r = self.overlay.record_screen(start);
        self.logged(
            if start { "record start" } else { "record stop" },
            Risk::Record,
            r,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_flyout_is_closed_and_never_typed_into() {
        let front = Cell::new("ShellHost.exe");
        assert!(leave_flyout(
            || front.get().into(),
            || front.set("notepad.exe")
        ));
        assert_eq!(front.get(), "notepad.exe");
        assert!(leave_flyout(|| front.get().into(), || panic!("no flyout")));
        assert!(!leave_flyout(|| "shellhost.exe".into(), || {}));
    }
}
