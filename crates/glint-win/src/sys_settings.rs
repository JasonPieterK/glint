//! Direct settings changes. Current user and official calls only, never HKLM, never security.
use crate::{Result, fail};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

fn set_dword(key: PCWSTR, name: PCWSTR, value: u32) -> Result<()> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
    // SAFETY: the data pointer is a 4 byte value that outlives the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            REG_DWORD.0,
            Some((&value as *const u32).cast()),
            4,
        )
    }
    .ok()
}

/// Tell open programs that a setting changed.
fn announce(area: PCWSTR) {
    // SAFETY: a broadcast with a static string; a hung window is skipped after the timeout.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(area.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

pub fn set_dark(dark: bool) -> Result<()> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    set_dword(key, w!("AppsUseLightTheme"), u32::from(!dark))?;
    set_dword(key, w!("SystemUsesLightTheme"), u32::from(!dark))?;
    announce(w!("ImmersiveColorSet"));
    Ok(())
}

pub fn set_transparency(on: bool) -> Result<()> {
    set_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("EnableTransparency"),
        u32::from(on),
    )?;
    announce(w!("ImmersiveColorSet"));
    Ok(())
}

pub fn taskbar_center(center: bool) -> Result<()> {
    set_dword(
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"),
        w!("TaskbarAl"),
        u32::from(center),
    )?;
    announce(w!("TraySettings"));
    Ok(())
}

pub fn taskbar_autohide(on: bool) -> Result<()> {
    use windows::Win32::UI::Shell::{ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        // SAFETY: plain lookup of the taskbar window.
        hWnd: unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }?,
        lParam: LPARAM(if on { ABS_AUTOHIDE as isize } else { 0 }),
        ..Default::default()
    };
    // SAFETY: data is a valid APPBARDATA with cbSize set.
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Explorer {
    Extensions,
    HiddenFiles,
    DesktopIcons,
}

pub fn explorer_show(what: Explorer, show: bool) -> Result<()> {
    use windows::Win32::UI::Shell::{
        SHELLSTATEA, SHGetSetSettings, SSF_HIDEICONS, SSF_SHOWALLOBJECTS, SSF_SHOWEXTENSIONS,
    };
    // the flag, its bit in the SHELLSTATE bit field, and the stored value
    let (mask, bit, value) = match what {
        Explorer::HiddenFiles => (SSF_SHOWALLOBJECTS, 0, show),
        Explorer::Extensions => (SSF_SHOWEXTENSIONS, 1, show),
        Explorer::DesktopIcons => (SSF_HIDEICONS, 12, !show),
    };
    let mut state = SHELLSTATEA {
        _bitfield1: i32::from(value) << bit,
        ..Default::default()
    };
    // SAFETY: state is valid; only the field named by the mask is written.
    unsafe { SHGetSetSettings(Some(&mut state), mask, true) };
    announce(w!("ShellState"));
    Ok(())
}

fn spi(action: SYSTEM_PARAMETERS_INFO_ACTION, ui: u32, pv: *mut c_void) -> Result<()> {
    // SAFETY: each caller passes the pointer form that its action documents.
    unsafe { SystemParametersInfoW(action, ui, Some(pv), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }
}

pub fn animations(on: bool) -> Result<()> {
    spi(
        SPI_SETCLIENTAREAANIMATION,
        0,
        usize::from(on) as *mut c_void,
    )?;
    let mut info = ANIMATIONINFO {
        cbSize: size_of::<ANIMATIONINFO>() as u32,
        iMinAnimate: i32::from(on),
    };
    spi(SPI_SETANIMATION, info.cbSize, (&raw mut info).cast())
}

/// 1 is slowest, 20 is fastest, 10 is the default.
pub fn mouse_speed(speed: u8) -> Result<()> {
    let speed = usize::from(speed.clamp(1, 20));
    spi(SPI_SETMOUSESPEED, 0, speed as *mut c_void)
}

pub fn swap_mouse(swapped: bool) -> Result<()> {
    spi(
        SPI_SETMOUSEBUTTONSWAP,
        u32::from(swapped),
        std::ptr::null_mut(),
    )
}

static OLD_WALLPAPER: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// Use a picture as the wallpaper. `name` is a full path, or a file in Pictures.
pub fn wallpaper(name: Option<&str>) -> Result<()> {
    let mut old = OLD_WALLPAPER.lock().unwrap_or_else(|e| e.into_inner());
    let mut path = match name {
        Some(n) => {
            let file = picture(n).ok_or_else(|| fail("I found no picture with that name."))?;
            let mut now = vec![0u16; 520];
            // SAFETY: the buffer length is passed in characters.
            unsafe {
                SystemParametersInfoW(
                    SPI_GETDESKWALLPAPER,
                    now.len() as u32,
                    Some(now.as_mut_ptr().cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )?;
            }
            *old = now;
            file.encode_utf16().chain([0]).collect()
        }
        None if old.is_empty() => return Err(fail("I have no earlier wallpaper to restore.")),
        None => old.clone(),
    };
    spi(SPI_SETDESKWALLPAPER, 0, path.as_mut_ptr().cast())
}

fn picture(name: &str) -> Option<String> {
    const TYPES: [&str; 4] = ["jpg", "jpeg", "png", "bmp"];
    let name = name.trim().trim_matches('"');
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let dir = std::path::Path::new(&home).join("Pictures");
    let full = dir.join(name); // an absolute name replaces the folder
    std::iter::once(full.clone())
        .chain(TYPES.iter().map(|t| dir.join(format!("{name}.{t}"))))
        .find(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| TYPES.contains(&e.to_lowercase().as_str()))
        })
        .map(|p| p.to_string_lossy().into_owned())
}

/// Switch the keyboard layout of the front window.
pub fn next_layout(forward: bool) -> Result<()> {
    // SAFETY: posts a documented request to the front window. 1 is HKL_NEXT, 0 is HKL_PREV.
    unsafe {
        PostMessageW(
            Some(GetForegroundWindow()),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(isize::from(forward)),
        )
    }
}

/// Seconds before a display change is undone.
pub const KEEP_SECONDS: u64 = 15;

/// Odd while a change waits for "keep display settings".
static PENDING: AtomicU64 = AtomicU64::new(0);
type Undo = Box<dyn FnOnce() -> Result<()> + Send>;
static UNDO: Mutex<Option<Undo>> = Mutex::new(None);

fn arm(undo: Undo) {
    *UNDO.lock().unwrap_or_else(|e| e.into_inner()) = Some(undo);
    let ticket = PENDING.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(KEEP_SECONDS));
        if PENDING.load(Ordering::SeqCst) == ticket {
            let _ = settle_display(false);
        }
    });
}

/// Keep the last display change, or undo it now.
pub fn settle_display(keep: bool) -> Result<()> {
    PENDING.fetch_add(1, Ordering::SeqCst);
    let undo = UNDO.lock().unwrap_or_else(|e| e.into_inner()).take();
    match undo {
        Some(_) if keep => Ok(()),
        Some(undo) => undo(),
        None => Err(fail("No display change is waiting.")),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Resolution(u32, u32),
    Refresh(u32),
    /// Degrees: 0, 90, 180 or 270.
    Rotate(u32),
}

fn current_mode() -> Result<DEVMODEW> {
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: mode is a valid out struct with dmSize set.
    if unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut mode) }.as_bool() {
        Ok(mode)
    } else {
        Err(fail("Windows gave no display mode."))
    }
}

fn apply(mode: &DEVMODEW) -> Result<()> {
    // Flags 0: the change is not saved until the user keeps it.
    // SAFETY: mode comes from EnumDisplaySettingsW.
    let r = unsafe { ChangeDisplaySettingsExW(None, Some(mode), None, CDS_TYPE(0), None) };
    if r == DISP_CHANGE_SUCCESSFUL {
        Ok(())
    } else {
        Err(fail("The screen does not support that mode."))
    }
}

/// Change the primary screen. It goes back after `KEEP_SECONDS` unless kept.
pub fn display(change: Display) -> Result<()> {
    let old = current_mode()?;
    let mut new = old;
    match change {
        Display::Resolution(w, h) => {
            (new.dmPelsWidth, new.dmPelsHeight) = (w, h);
            new.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
        }
        Display::Refresh(hz) => {
            new.dmDisplayFrequency = hz;
            new.dmFields = DM_DISPLAYFREQUENCY;
        }
        Display::Rotate(degrees) => {
            let turn = DEVMODE_DISPLAY_ORIENTATION(degrees / 90 % 4);
            // SAFETY: a display DEVMODE uses this side of the union.
            let was = unsafe { old.Anonymous1.Anonymous2.dmDisplayOrientation };
            new.Anonymous1.Anonymous2.dmDisplayOrientation = turn;
            if (was.0 + turn.0) % 2 == 1 {
                (new.dmPelsWidth, new.dmPelsHeight) = (old.dmPelsHeight, old.dmPelsWidth);
            }
            new.dmFields = DM_DISPLAYORIENTATION | DM_PELSWIDTH | DM_PELSHEIGHT;
        }
    }
    apply(&new)?;
    let mut back = old;
    back.dmFields = new.dmFields;
    arm(Box::new(move || apply(&back)));
    Ok(())
}

/// 0 = PC screen only, 1 = duplicate, 2 = extend, 3 = second screen only.
pub fn projection(kind: u8) -> Result<()> {
    use windows::Win32::Devices::Display::*;
    let topology = [
        SDC_TOPOLOGY_INTERNAL,
        SDC_TOPOLOGY_CLONE,
        SDC_TOPOLOGY_EXTEND,
        SDC_TOPOLOGY_EXTERNAL,
    ][usize::from(kind.min(3))];
    let (mut paths, mut modes) = (0u32, 0u32);
    let mut old = DISPLAYCONFIG_TOPOLOGY_ID::default();
    // SAFETY: the buffers have the sizes that Windows asked for.
    unsafe {
        GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut paths, &mut modes).ok()?;
        let mut p = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut m = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        QueryDisplayConfig(
            QDC_DATABASE_CURRENT,
            &mut paths,
            p.as_mut_ptr(),
            &mut modes,
            m.as_mut_ptr(),
            Some(&mut old),
        )
        .ok()?;
    }
    let set = |t: SET_DISPLAY_CONFIG_FLAGS| {
        // SAFETY: a topology change takes no arrays.
        match unsafe { SetDisplayConfig(None, None, t | SDC_APPLY) } {
            0 => Ok(()),
            _ => Err(fail("Windows cannot use that display mode here.")),
        }
    };
    set(topology)?;
    arm(Box::new(move || {
        // the topology id and the set flag have the same bits
        set(SET_DISPLAY_CONFIG_FLAGS(old.0 as u32))
    }));
    Ok(())
}

fn powercfg(args: &[&str]) -> Result<()> {
    use std::os::windows::process::CommandExt;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let ok = std::process::Command::new(format!("{root}\\System32\\powercfg.exe"))
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(fail("This PC does not have that power setting."))
    }
}

/// 0 = power saver, 1 = balanced, 2 = high performance.
pub fn power_plan(plan: u8) -> Result<()> {
    powercfg(&[
        "/setactive",
        ["SCHEME_MAX", "SCHEME_BALANCED", "SCHEME_MIN"][usize::from(plan.min(2))],
    ])
}

/// Minutes until the PC sleeps or the screen turns off, plugged in and on battery. 0 is never.
pub fn timeout(screen: bool, minutes: u16) -> Result<()> {
    let what = if screen { "monitor" } else { "standby" };
    for source in ["ac", "dc"] {
        powercfg(&[
            "/change",
            &format!("{what}-timeout-{source}"),
            &minutes.to_string(),
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_change_can_be_kept_or_undone() {
        static UNDONE: AtomicU64 = AtomicU64::new(0);
        let undo = || {
            UNDONE.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        arm(Box::new(undo));
        settle_display(true).unwrap();
        arm(Box::new(undo));
        settle_display(false).unwrap();
        assert_eq!(UNDONE.load(Ordering::SeqCst), 1);
        assert!(settle_display(false).is_err());
    }

    #[test]
    fn only_picture_files() {
        assert_eq!(picture("C:\\Windows\\System32\\notepad.exe"), None);
    }
}
