//! Window list, foreground window, app launch.
use crate::{Rect, Result, fail};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;
use windows::core::{HSTRING, PWSTR};

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
    /// File name of the exe, for example "notepad.exe". Empty if access is denied.
    pub process_name: String,
    pub rect: Rect,
    /// 96 means 100 percent.
    pub dpi: u32,
}

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

/// Describe one window, or None if it has no title or is gone.
pub fn info(h: isize) -> Option<WindowInfo> {
    let w = hwnd(h);
    // SAFETY: all calls take a window handle and write only to local buffers.
    unsafe {
        let len = GetWindowTextLengthW(w);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(w, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        Some(WindowInfo {
            hwnd: h,
            title,
            pid,
            process_name: process_name(pid),
            rect: Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            dpi: GetDpiForWindow(w),
        })
    }
}

fn process_name(pid: u32) -> String {
    // SAFETY: the handle is closed on every path; the buffer length is passed in `len`.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        if ok.is_err() {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().unwrap_or("").to_string()
    }
}

/// The window the user is working in.
pub fn foreground() -> Option<WindowInfo> {
    // SAFETY: no arguments, returns a handle or null.
    let h = unsafe { GetForegroundWindow() };
    if h.0.is_null() {
        None
    } else {
        info(h.0 as isize)
    }
}

/// A window that can show pixels, titled or not.
pub struct VisibleWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub rect: Rect,
    pub hung: bool,
}

/// All visible, not minimized, non-cloaked top-level windows.
pub fn visible_windows() -> Vec<VisibleWindow> {
    handles()
        .into_iter()
        .filter_map(|h| {
            let w = hwnd(h);
            let (mut pid, mut r) = (0u32, RECT::default());
            // SAFETY: read-only queries; both out pointers are valid for the calls.
            unsafe {
                if IsIconic(w).as_bool() {
                    return None;
                }
                GetWindowThreadProcessId(w, Some(&mut pid));
                GetWindowRect(w, &mut r).ok()?;
                Some(VisibleWindow {
                    hwnd: h,
                    pid,
                    rect: Rect {
                        left: r.left,
                        top: r.top,
                        right: r.right,
                        bottom: r.bottom,
                    },
                    hung: IsHungAppWindow(w).as_bool(),
                })
            }
        })
        .collect()
}

pub fn exists(h: isize) -> bool {
    // SAFETY: read-only query; any value is accepted.
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}

/// All visible, titled, non-cloaked top-level windows.
pub fn list_windows() -> Vec<WindowInfo> {
    handles().into_iter().filter_map(info).collect()
}

fn handles() -> Vec<isize> {
    unsafe extern "system" fn each(w: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the &mut Vec we passed below and outlives the call.
        unsafe {
            let handles = &mut *(out.0 as *mut Vec<isize>);
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if IsWindowVisible(w).as_bool() && cloaked == 0 {
                handles.push(w.0 as isize);
            }
        }
        true.into()
    }
    let mut handles: Vec<isize> = Vec::new();
    // SAFETY: the callback only touches `handles`, which lives past the call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut handles as *mut _ as isize));
    }
    handles
}

/// The shell does not know these everyday names.
fn shell_name(name: &str) -> &str {
    match name.to_ascii_lowercase().as_str() {
        "calculator" | "kalkulator" => "calc",
        "file explorer" => "explorer",
        "settings" | "pengaturan" => "ms-settings:",
        "google chrome" => "chrome",
        _ => name,
    }
}

/// Launch an app by name or path ("notepad", "calc", "C:\\x\\app.exe") via the shell.
pub fn launch_app(name: &str) -> Result<()> {
    let name = shell_name(name);
    // SAFETY: all strings are valid for the call; ShellExecuteW copies them.
    let r = unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from(name),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(fail("launch failed"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn everyday_names() {
        assert_eq!(super::shell_name("Calculator"), "calc");
        assert_eq!(super::shell_name("settings"), "ms-settings:");
        assert_eq!(super::shell_name("notepad"), "notepad");
    }
}
