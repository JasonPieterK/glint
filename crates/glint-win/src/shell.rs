//! Window lookup, show and hide, cursor and foreground checks for the pill.
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

/// Find a top-level window of this process by exact title.
pub fn find_window(title: &str) -> Option<isize> {
    // Titles match without case and across processes, so check the owner of each match.
    let mut after = None;
    loop {
        // SAFETY: plain lookup; a null result comes back as Err.
        let h = unsafe { FindWindowExW(None, after, None, &HSTRING::from(title)) }.ok()?;
        let mut pid = 0u32;
        // SAFETY: pid is a valid out pointer.
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == std::process::id() {
            return Some(h.0 as isize);
        }
        after = Some(h);
    }
}

pub fn is_visible(h: isize) -> bool {
    // SAFETY: read-only query on a window handle.
    unsafe { IsWindowVisible(hwnd(h)).as_bool() }
}

/// Scale of the monitor at this screen point, 1.0 at 96 DPI. None where there is no monitor.
pub fn scale_at(x: i32, y: i32) -> Option<f32> {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut dx, mut dy) = (96u32, 96u32);
    // SAFETY: read-only queries; both out pointers are valid.
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL);
        if m.is_invalid() {
            return None;
        }
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    Some(dx as f32 / 96.0)
}

/// Window rectangle on the screen, in physical pixels.
pub fn window_rect(h: isize) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: r is a valid out pointer.
    unsafe { GetWindowRect(hwnd(h), &mut r) }.ok()?;
    Some(r)
}

/// Make the window at least `w` x `ht` pixels. The top and the center stay. Gives its new size.
pub fn grow(h: isize, w: i32, ht: i32) -> Option<(i32, i32)> {
    // a minimized window has a place far off the screen
    let r = window_rect(h).filter(|_| !is_minimized(h))?;
    let (old_w, old_h) = (r.right - r.left, r.bottom - r.top);
    let (w, ht) = (w.max(old_w), ht.max(old_h));
    if (w, ht) != (old_w, old_h) {
        // SAFETY: plain call on a window handle. Size and position change together.
        unsafe {
            SetWindowPos(
                hwnd(h),
                None,
                r.left - (w - old_w) / 2,
                r.top,
                w,
                ht,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .ok()?;
    }
    Some((w, ht))
}

/// Show without taking focus, also from the taskbar. Works while egui is not repainting.
pub fn show(h: isize) {
    // SAFETY: plain call on a window handle.
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_SHOWNOACTIVATE);
    }
}

/// Take the window off the screen. Its taskbar button stays.
pub fn minimize(h: isize) {
    // SAFETY: plain call on a window handle.
    unsafe {
        let _ = ShowWindow(hwnd(h), SW_MINIMIZE);
    }
}

pub fn is_minimized(h: isize) -> bool {
    // SAFETY: read-only query on a window handle.
    unsafe { IsIconic(hwnd(h)).as_bool() }
}

/// True if the foreground window belongs to this process.
pub fn foreground_is_self() -> bool {
    // SAFETY: read-only queries; pid is a valid out pointer.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        pid == std::process::id()
    }
}

/// Cursor position relative to the window's top-left, in physical pixels.
pub fn cursor_in_window(h: isize) -> Option<(i32, i32)> {
    let (mut p, mut r) = (POINT::default(), RECT::default());
    // SAFETY: both out pointers are valid for the calls.
    unsafe {
        GetCursorPos(&mut p).ok()?;
        GetWindowRect(hwnd(h), &mut r).ok()?;
    }
    Some((p.x - r.left, p.y - r.top))
}

/// Remove the Windows 11 border, shadow and rounded corners that DWM adds around a borderless window.
pub fn remove_dwm_frame(h: isize) {
    use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
    let set = |attr: i32, value: u32| {
        // SAFETY: value is a valid 4 byte attribute payload that outlives the call.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd(h),
                DWMWINDOWATTRIBUTE(attr),
                (&value as *const u32).cast(),
                4,
            );
        }
    };
    // winit keeps WS_CAPTION on undecorated windows, and DWM draws a 1 px line at the top for it
    // SAFETY: read-modify-write of the window style, then a frame refresh.
    unsafe {
        let old = GetWindowLongPtrW(hwnd(h), GWL_STYLE);
        SetWindowLongPtrW(hwnd(h), GWL_STYLE, old & !(WS_CAPTION.0 as isize));
        let _ = SetWindowPos(
            hwnd(h),
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    // Never disable DWM non-client rendering here: Windows then paints a classic (Windows 7 look)
    // title bar each time the caption style comes back.
    set(33, 1); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND
    set(34, 0xFFFF_FFFE); // DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE
}

/// Bring a window to the front and give it the keyboard.
pub fn activate(h: isize) {
    // SAFETY: plain calls on a window handle; failure only means the OS refused the focus change.
    unsafe {
        let _ = ShowWindow(hwnd(h), if is_minimized(h) { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd(h));
    }
}

/// Give another window the keyboard. Works while this process owns the foreground.
pub fn set_foreground(h: isize) {
    // SAFETY: plain call on a window handle.
    unsafe {
        let _ = SetForegroundWindow(hwnd(h));
    }
}

/// True when the window under the mouse belongs to this process.
pub fn cursor_over_self() -> bool {
    let mut p = POINT::default();
    // SAFETY: p is a valid out pointer; the other calls only read window state.
    unsafe {
        if GetCursorPos(&mut p).is_err() {
            return false;
        }
        let w = WindowFromPoint(p);
        if w.0.is_null() {
            return false;
        }
        let root = GetAncestor(w, GA_ROOT);
        let mut pid = 0u32;
        GetWindowThreadProcessId(if root.0.is_null() { w } else { root }, Some(&mut pid));
        pid == std::process::id()
    }
}

/// True for the first process that asks with this name. Later ones get false.
pub fn single_instance(name: &str) -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    // SAFETY: the handle is leaked on purpose so the mutex lives as long as the process.
    unsafe {
        match CreateMutexW(None, false, &HSTRING::from(name)) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => true,
        }
    }
}

fn event(name: &str) -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::System::Threading::CreateEventW;
    // SAFETY: opens or creates a named auto-reset event.
    unsafe { CreateEventW(None, false, false, &HSTRING::from(name)).ok() }
}

/// Call `f` on a new thread each time another process calls `signal` with this name.
pub fn on_signal(name: &str, mut f: impl FnMut() + Send + 'static) {
    use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    let Some(h) = event(name) else { return };
    let h = h.0 as isize;
    std::thread::spawn(move || {
        // SAFETY: the handle is never closed, so it stays valid for the process.
        while unsafe { WaitForSingleObject(HANDLE(h as *mut _), INFINITE) } == WAIT_OBJECT_0 {
            f();
        }
    });
}

/// Wake the `on_signal` of the running instance and let it take the foreground.
pub fn signal(name: &str) {
    use windows::Win32::System::Threading::SetEvent;
    let Some(h) = event(name) else { return };
    // SAFETY: plain calls; a failure only means the other process is not woken or focused.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = SetEvent(h);
    }
}

/// Put the window back on top of the other topmost windows. Does not show or focus it.
pub fn topmost(h: isize) {
    // SAFETY: plain call on a window handle.
    unsafe {
        let _ = SetWindowPos(
            hwnd(h),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Left edge that centers a window on the primary monitor, whose origin is always 0,0.
fn centered_x(screen_w: i32, window_w: i32) -> i32 {
    (screen_w - window_w) / 2
}

/// Keep the window at the top center of the primary monitor. Moves only when it is elsewhere.
pub fn anchor_top(h: isize) {
    let mut r = RECT::default();
    // SAFETY: r is a valid out pointer; the other calls read a metric and move the window.
    unsafe {
        if is_minimized(h) || GetWindowRect(hwnd(h), &mut r).is_err() {
            return;
        }
        let x = centered_x(GetSystemMetrics(SM_CXSCREEN), r.right - r.left);
        // 1 px above the screen: Windows draws a 1 px line on the top row.
        if (r.left, r.top) != (x, -1) {
            let _ = SetWindowPos(
                hwnd(h),
                None,
                x,
                -1,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// Let a windows-subsystem build print to the console that started it.
pub fn attach_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: plain call; it fails harmlessly when there is no parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_on_the_primary_monitor() {
        assert_eq!(centered_x(1920, 260), 830);
        assert_eq!(centered_x(2560, 440), 1060);
    }

    #[test]
    fn signal_wakes_the_listener() {
        let name = format!("Local\\GlintTest{}", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        on_signal(&name, move || {
            let _ = tx.send(());
        });
        signal(&name);
        assert!(rx.recv_timeout(std::time::Duration::from_secs(2)).is_ok());
    }
}
