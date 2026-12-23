//! Real key presses only. Keys sent with SendInput carry the injected flag and are skipped,
//! so our own typing never looks like the user. Also spots two Escape presses within one second.
use std::sync::Once;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Tick of the last real key press. 0 means none yet.
static LAST_KEY: AtomicU32 = AtomicU32::new(0);
static LAST_ESC: AtomicU32 = AtomicU32::new(0);
static DOUBLE_ESC: AtomicBool = AtomicBool::new(false);
static START: Once = Once::new();

const DOUBLE_ESC_MS: u32 = 1000;

/// Pure rule: is this Escape the second of a pair?
pub fn is_double(prev: u32, now: u32) -> bool {
    prev != 0 && now.wrapping_sub(prev) <= DOUBLE_ESC_MS
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && (w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN) {
        // SAFETY: for HC_ACTION on a low-level keyboard hook, lParam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.flags.0 & LLKHF_INJECTED.0 == 0 {
            // SAFETY: plain tick read.
            let now = unsafe { GetTickCount() }.max(1);
            LAST_KEY.store(now, Ordering::Relaxed);
            if k.vkCode == VK_ESCAPE.0 as u32 {
                if is_double(LAST_ESC.load(Ordering::Relaxed), now) {
                    DOUBLE_ESC.store(true, Ordering::SeqCst);
                    LAST_ESC.store(0, Ordering::Relaxed);
                } else {
                    LAST_ESC.store(now, Ordering::Relaxed);
                }
            }
        }
    }
    // SAFETY: passing the event on, as the hook contract asks.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Install the hook once, on its own thread with a message loop.
pub fn start() {
    START.call_once(|| {
        std::thread::spawn(|| {
            // SAFETY: the hook lives as long as this thread's message loop, which never ends.
            unsafe {
                let module = GetModuleHandleW(None).ok();
                if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module.map(Into::into), 0).is_err()
                {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            }
        });
    });
}

/// Current tick, the same clock as `last_key_tick`.
pub fn now() -> u32 {
    // SAFETY: plain tick read.
    unsafe { GetTickCount() }
}

/// Tick of the last real key press, if any.
pub fn last_key_tick() -> Option<u32> {
    Some(LAST_KEY.load(Ordering::Relaxed)).filter(|t| *t != 0)
}

/// True once per double Escape.
pub fn take_double_esc() -> bool {
    DOUBLE_ESC.swap(false, Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_escape_window() {
        assert!(is_double(1000, 1900));
        assert!(!is_double(1000, 2100));
        assert!(!is_double(0, 5));
        assert!(is_double(u32::MAX - 100, 200));
    }
}
