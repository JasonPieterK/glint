//! Where Windows keeps the user folders.
use std::path::PathBuf;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Copy)]
pub enum Folder {
    Desktop,
    Documents,
    Downloads,
}

pub fn known(folder: Folder) -> Option<PathBuf> {
    let id = match folder {
        Folder::Desktop => &FOLDERID_Desktop,
        Folder::Documents => &FOLDERID_Documents,
        Folder::Downloads => &FOLDERID_Downloads,
    };
    // SAFETY: the returned string is ours to free, once, after the copy.
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    }
}

/// Move a file. Fails when `to` exists, so nothing is replaced.
pub fn move_new(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::MoveFileW;
    use windows::core::PCWSTR;
    let wide = |p: &std::path::Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both strings end with zero and live for the call.
    unsafe { MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr())) }.map_err(std::io::Error::other)
}

/// Seconds to add to UTC for local time now.
// shortcut: today's offset also for old dates, one hour off across a daylight saving change
pub fn utc_offset() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    // SAFETY: no arguments.
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let minutes = |d: u16, h: u16, m: u16| i64::from(d) * 1440 + i64::from(h) * 60 + i64::from(m);
    let mut diff = minutes(l.wDay, l.wHour, l.wMinute) - minutes(u.wDay, u.wHour, u.wMinute);
    // the two dates are in different months
    if diff.abs() > 1440 {
        diff -= diff.signum() * (diff.abs() + 720) / 1440 * 1440;
    }
    diff * 60
}
