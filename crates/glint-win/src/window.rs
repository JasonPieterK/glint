//! Window helpers for glint-app: capture exclusion, click-through, DPI.
use crate::Result;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::*;

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

/// True when a click at this screen point lands on a window of this process.
pub fn is_own(x: i32, y: i32) -> bool {
    let mut pid = 0u32;
    // SAFETY: plain lookups; a null window leaves pid 0. pid is a valid out pointer.
    unsafe {
        let h = WindowFromPoint(windows::Win32::Foundation::POINT { x, y });
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid == std::process::id()
}

/// Hide the window from screen capture (needs Windows 10 2004 or newer).
pub fn exclude_from_capture(h: isize) -> Result<()> {
    // SAFETY: plain call on a window handle; failure comes back as Err.
    unsafe { SetWindowDisplayAffinity(hwnd(h), WDA_EXCLUDEFROMCAPTURE) }
}

/// Turn mouse passthrough on or off. Changes only the extended style, and only when it differs.
pub fn set_click_through(h: isize, on: bool) {
    let bits = (WS_EX_LAYERED | WS_EX_TRANSPARENT).0 as isize;
    // SAFETY: read-modify-write of the extended style of a window handle.
    unsafe {
        let old = GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE);
        let new = if on { old | bits } else { old & !bits };
        if new != old {
            SetWindowLongPtrW(hwnd(h), GWL_EXSTYLE, new);
        }
    }
}

/// Limit the window to `[left, top, right, bottom]`, in pixels from its top left corner.
/// Outside of it nothing shows, and clicks go to the window below.
pub fn set_region(h: isize, r: [i32; 4]) {
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
    // SAFETY: plain calls; the window owns the region after the call.
    unsafe {
        let region = CreateRectRgn(r[0], r[1], r[2], r[3]);
        SetWindowRgn(hwnd(h), Some(region), false);
    }
}

/// Let mouse clicks pass through the window and keep it out of focus and Alt+Tab.
pub fn make_click_through(h: isize) {
    // SAFETY: read-modify-write of the extended style of a window handle.
    unsafe {
        let old = GetWindowLongPtrW(hwnd(h), GWL_EXSTYLE);
        let add =
            (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW).0 as isize;
        SetWindowLongPtrW(hwnd(h), GWL_EXSTYLE, old | add);
    }
}

/// Make this process per-monitor DPI aware. Call first, before any window exists.
pub fn set_dpi_aware() -> Result<()> {
    // SAFETY: process-wide setting with a constant argument.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::w;

    #[test]
    fn style_changes_keep_the_caption_off() {
        // SAFETY: a hidden window of a system class, destroyed below.
        let win = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                None,
                WS_CAPTION,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let h = win.0 as isize;
        // SAFETY: read-only queries on the window made above.
        let get = |i| unsafe { GetWindowLongPtrW(win, i) };
        let caption = WS_CAPTION.0 as isize;
        let through = WS_EX_TRANSPARENT.0 as isize;
        crate::shell::remove_dwm_frame(h);
        set_click_through(h, true);
        assert_eq!(get(GWL_STYLE) & caption, 0);
        assert_ne!(get(GWL_EXSTYLE) & through, 0);
        set_click_through(h, false);
        assert_eq!(get(GWL_STYLE) & caption, 0);
        assert_eq!(get(GWL_EXSTYLE) & through, 0);
        // SAFETY: the window made above.
        unsafe { DestroyWindow(win) }.unwrap();
    }
}
