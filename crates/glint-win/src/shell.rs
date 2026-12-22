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

/// Show without taking focus, or hide. Works while egui is not repainting.
pub fn show(h: isize, visible: bool) {
    // SAFETY: plain call on a window handle.
    unsafe {
        let _ = ShowWindow(hwnd(h), if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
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
        let _ = ShowWindow(hwnd(h), SW_SHOW);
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

/// Let a windows-subsystem build print to the console that started it.
pub fn attach_console() {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: plain call; it fails harmlessly when there is no parent console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
