//! Move, resize and close top-level windows. The choice of window and place is in glint-core.
use crate::{Rect, Result, apps, fail};
use std::collections::BTreeMap;
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING};

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

fn rect(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// A window the user sees on the taskbar.
#[derive(Clone, Debug)]
pub struct Top {
    pub hwnd: isize,
    pub pid: u32,
    /// Program file name, for example `chrome.exe`.
    pub app: String,
    /// Name the program file gives itself, for example `Google Chrome`.
    pub product: String,
    pub title: String,
    /// Visible frame, without the invisible resize borders.
    pub frame: Rect,
    /// Index into `work_areas`.
    pub monitor: usize,
    pub minimized: bool,
    pub maximized: bool,
}

/// Handle and work area of each monitor, primary first, then left to right.
fn monitors() -> Vec<(isize, Rect)> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the &mut Vec passed below and outlives the call.
        unsafe {
            let v = &mut *(out.0 as *mut Vec<(bool, isize, Rect)>);
            let mut mi = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(m, &mut mi).as_bool() {
                v.push((mi.dwFlags & 1 != 0, m.0 as isize, rect(mi.rcWork)));
            }
        }
        true.into()
    }
    let mut v: Vec<(bool, isize, Rect)> = Vec::new();
    // SAFETY: the callback only touches `v`, which outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|(primary, _, r)| (!*primary, r.left, r.top));
    v.into_iter().map(|(_, m, r)| (m, r)).collect()
}

/// Screen area of each monitor without the taskbar, in physical pixels.
pub fn work_areas() -> Vec<Rect> {
    monitors().into_iter().map(|(_, r)| r).collect()
}

fn frame(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: the out pointer and its size match a RECT.
    unsafe {
        DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut _ as *mut _,
            size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    Some(r)
}

/// App windows in z-order, front first. No tool windows, dialogs, shell surfaces or own windows.
pub fn windows() -> Vec<Top> {
    let mons = monitors();
    apps::list_windows()
        .into_iter()
        .filter_map(|w| {
            let h = hwnd(w.hwnd);
            let mut class = [0u16; 64];
            // SAFETY: read-only queries on a window handle with local buffers.
            let (ex, owned, n, min, max, mon) = unsafe {
                (
                    GetWindowLongPtrW(h, GWL_EXSTYLE) as u32,
                    GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null()),
                    GetClassNameW(h, &mut class),
                    IsIconic(h).as_bool(),
                    IsZoomed(h).as_bool(),
                    MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST),
                )
            };
            let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
            let shell = ["Progman", "WorkerW", "Shell_TrayWnd"].contains(&class.as_str());
            if shell
                || w.pid == std::process::id()
                || ex & WS_EX_TOOLWINDOW.0 != 0
                || owned && ex & WS_EX_APPWINDOW.0 == 0
            {
                return None;
            }
            Some(Top {
                hwnd: w.hwnd,
                pid: w.pid,
                product: product(w.pid, &w.process_name),
                app: w.process_name,
                title: w.title,
                frame: frame(h).map(rect).unwrap_or(w.rect),
                monitor: mons.iter().position(|m| m.0 == mon.0 as isize).unwrap_or(0),
                minimized: min,
                maximized: max,
            })
        })
        .collect()
}

/// FileDescription of the program file, else ProductName. Cached by path.
fn product(pid: u32, exe: &str) -> String {
    static CACHE: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
    let path = apps::process_path(pid);
    // one frame process hosts many packaged apps: its own name says nothing
    if path.is_empty() || exe.eq_ignore_ascii_case("ApplicationFrameHost.exe") {
        return String::new();
    }
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry(path)
        .or_insert_with_key(|p| version_name(p).unwrap_or_default())
        .clone()
}

fn version_name(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: the block has the size Windows asked for; returned pointers point into it.
    unsafe {
        let len = GetFileVersionInfoSizeW(&path, None);
        if len == 0 {
            return None;
        }
        let mut block = vec![0u8; len as usize];
        GetFileVersionInfoW(&path, None, len, block.as_mut_ptr().cast()).ok()?;
        let query = |key: &str| {
            let mut at = std::ptr::null_mut();
            let mut n = 0u32;
            VerQueryValueW(block.as_ptr().cast(), &HSTRING::from(key), &mut at, &mut n)
                .as_bool()
                .then_some((at as *const u16, n as usize))
                .filter(|v| v.1 > 0)
        };
        let (lang, _) = query(r"\VarFileInfo\Translation")?;
        let (lang, page) = (*lang, *lang.add(1));
        ["FileDescription", "ProductName"].iter().find_map(|k| {
            let (text, n) = query(&format!(r"\StringFileInfo\{lang:04x}{page:04x}\{k}"))?;
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
            let s = s.trim_end_matches('\0').trim();
            (!s.is_empty()).then(|| s.to_string())
        })
    }
}

/// The front window of a running program with this exe or product name.
pub fn running(name: &str) -> Option<isize> {
    let plain = |s: &str| s.to_lowercase().replace(' ', "");
    let want = plain(name);
    windows()
        .into_iter()
        .find(|w| {
            let exe = plain(&w.app);
            !want.is_empty()
                && (exe.strip_suffix(".exe").unwrap_or(&exe) == want || plain(&w.product) == want)
        })
        .map(|w| w.hwnd)
}

fn alive(h: HWND) -> Result<()> {
    // SAFETY: read-only queries; any handle value is accepted.
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return Err(fail("The window is gone."));
        }
        if IsHungAppWindow(h).as_bool() {
            return Err(fail("The window does not respond."));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    Minimize,
    Maximize,
    Restore,
}

pub fn show(h: isize, how: Show) -> Result<()> {
    let h = hwnd(h);
    alive(h)?;
    let cmd = match how {
        Show::Minimize => SW_MINIMIZE,
        Show::Maximize => SW_MAXIMIZE,
        Show::Restore => SW_RESTORE,
    };
    // SAFETY: plain calls on a live window. SetForegroundWindow may be refused; that is fine.
    unsafe {
        let _ = ShowWindow(h, cmd);
        if how != Show::Minimize {
            let _ = SetForegroundWindow(h);
        }
    }
    Ok(())
}

/// Put the visible frame of a window on `to`.
pub fn set_frame(h: isize, to: Rect) -> Result<()> {
    let h = hwnd(h);
    alive(h)?;
    // SAFETY: plain calls on a live window with local out values.
    unsafe {
        if IsIconic(h).as_bool() || IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        // Twice: a move to a monitor with another DPI changes the size of the invisible borders.
        for _ in 0..2 {
            let mut outer = RECT::default();
            GetWindowRect(h, &mut outer)?;
            let seen = frame(h).unwrap_or(outer);
            let x = to.left - (seen.left - outer.left);
            let y = to.top - (seen.top - outer.top);
            let right = to.right + (outer.right - seen.right);
            let bottom = to.bottom + (outer.bottom - seen.bottom);
            SetWindowPos(
                h,
                Some(HWND_TOP),
                x,
                y,
                right - x,
                bottom - y,
                SWP_NOACTIVATE,
            )?;
        }
        let _ = SetForegroundWindow(h);
    }
    Ok(())
}

/// Ask the window to close, the same as its close button.
pub fn close(h: isize) -> Result<()> {
    // SAFETY: posts one message and does not wait.
    unsafe { PostMessageW(Some(hwnd(h)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
}

/// End a process. The caller decides which processes are safe to end.
pub fn kill(pid: u32) -> Result<()> {
    if pid == std::process::id() {
        return Err(fail("Glint does not end itself."));
    }
    // SAFETY: the handle is closed after the call.
    unsafe {
        let p = OpenProcess(PROCESS_TERMINATE, false, pid)?;
        let done = TerminateProcess(p, 1);
        let _ = CloseHandle(p);
        done
    }
}
