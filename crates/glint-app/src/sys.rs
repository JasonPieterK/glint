use std::ffi::c_void;
use std::os::windows::process::CommandExt;

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn reg(args: &[&str]) -> bool {
    // CREATE_NO_WINDOW
    std::process::Command::new("reg.exe")
        .args(args)
        .creation_flags(0x0800_0000)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// The registry is the truth: the installer writes the same value.
pub fn opens_at_login() -> bool {
    reg(&["query", RUN_KEY, "/v", "Glint"])
}

pub fn set_open_at_login(on: bool) -> bool {
    if on == opens_at_login() {
        return true;
    }
    if !on {
        return reg(&["delete", RUN_KEY, "/v", "Glint", "/f"]);
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    reg(&[
        "add",
        RUN_KEY,
        "/v",
        "Glint",
        "/t",
        "REG_SZ",
        "/d",
        &format!("\"{}\"", exe.display()),
        "/f",
    ])
}

#[repr(C)]
struct HighContrast {
    size: u32,
    flags: u32,
    scheme: *mut u16,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, ini: u32) -> i32;
    fn GetSysColor(index: i32) -> u32;
}

/// Windows animation setting ("Show animations in Windows"). Defaults to on.
pub fn animations_on() -> bool {
    let mut on: i32 = 1;
    // SPI_GETCLIENTAREAANIMATION
    unsafe { SystemParametersInfoW(0x1042, 0, (&mut on as *mut i32).cast(), 0) };
    on != 0
}

pub fn high_contrast() -> bool {
    let mut hc = HighContrast {
        size: size_of::<HighContrast>() as u32,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    // SPI_GETHIGHCONTRAST, HCF_HIGHCONTRASTON = 1
    let ok =
        unsafe { SystemParametersInfoW(0x42, hc.size, (&mut hc as *mut HighContrast).cast(), 0) };
    ok != 0 && hc.flags & 1 != 0
}

/// COLORREF (0x00BBGGRR) of a system color index.
pub fn sys_color(index: i32) -> u32 {
    unsafe { GetSysColor(index) }
}
