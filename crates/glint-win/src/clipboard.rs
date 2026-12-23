//! Clipboard text. Nothing here logs what it reads or writes.
use crate::{Result, fail};
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;

/// Closes the clipboard when dropped.
struct Open;

impl Open {
    fn new() -> Result<Open> {
        // another program can hold the clipboard for a moment
        for _ in 0..10 {
            // SAFETY: no owner window.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Ok(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Err(fail("The clipboard is busy."))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: only exists while this thread holds the clipboard.
        let _ = unsafe { CloseClipboard() };
    }
}

/// A number that changes on every clipboard write.
pub fn sequence() -> u32 {
    // SAFETY: plain read.
    unsafe { GetClipboardSequenceNumber() }
}

/// None when the clipboard holds no text.
pub fn get() -> Option<String> {
    let _open = Open::new().ok()?;
    // SAFETY: the handle stays valid while the clipboard is open, and the read stops at
    // the block size.
    unsafe {
        let h = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0.into()).ok()?.0);
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            return None;
        }
        let all = std::slice::from_raw_parts(p, GlobalSize(h) / 2);
        let len = all.iter().position(|c| *c == 0).unwrap_or(all.len());
        let text = String::from_utf16_lossy(&all[..len]);
        let _ = GlobalUnlock(h);
        Some(text)
    }
}

/// Replace the clipboard with plain text.
pub fn set(text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let _open = Open::new()?;
    // SAFETY: the block holds `wide`; the system owns it after SetClipboardData.
    unsafe {
        EmptyClipboard()?;
        let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            return Err(fail("GlobalLock failed"));
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        let _ = GlobalUnlock(h);
        SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(h.0)))?;
    }
    Ok(())
}
