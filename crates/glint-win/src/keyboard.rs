//! Real key presses only. Keys sent with SendInput carry the injected flag and are skipped,
//! so our own typing never looks like the user. Also spots two Escape presses within one second.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Tick of the last real key press. 0 means none yet.
static LAST_KEY: AtomicU32 = AtomicU32::new(0);
static LAST_ESC: AtomicU32 = AtomicU32::new(0);
static DOUBLE_ESC: AtomicBool = AtomicBool::new(false);

const DOUBLE_ESC_MS: u32 = 1000;

/// What the hotkey recorder heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Recorded {
    /// Hotkey text such as `ctrl+alt+space`.
    Keys(String),
    /// A key that cannot be part of a hotkey.
    Unsupported,
    Cancel,
}

static RECORDING: AtomicBool = AtomicBool::new(false);
/// Modifiers held while recording: ctrl, alt, shift, win, left and right apart.
static HELD: AtomicU32 = AtomicU32::new(0);
static RECORDED: Mutex<Option<Recorded>> = Mutex::new(None);
const MODS: [&str; 4] = ["ctrl", "alt", "shift", "win"];

/// The bit of a modifier key, left and right.
fn mod_bit(vk: u32) -> Option<u32> {
    // VK_LSHIFT 0xA0 to VK_RMENU 0xA5, VK_LWIN 0x5B and VK_RWIN 0x5C
    let bit = match vk {
        0xA2 => 0,
        0xA3 => 1,
        0xA4 => 2,
        0xA5 => 3,
        0xA0 => 4,
        0xA1 => 5,
        0x5B => 6,
        0x5C => 7,
        _ => return None,
    };
    Some(1 << bit)
}

/// The held modifiers as hotkey text parts.
fn mods(mask: u32) -> Vec<&'static str> {
    MODS.iter()
        .enumerate()
        .filter(|(i, _)| mask & (0b11 << (i * 2)) != 0)
        .map(|(_, n)| *n)
        .collect()
}

/// A key pressed while `mask` is held, as hotkey text.
pub fn combo(mask: u32, vk: u32) -> Recorded {
    let key = match vk {
        0x1B if mask == 0 => return Recorded::Cancel,
        0x20 => "space".to_string(),
        0x0D => "enter".to_string(),
        0x09 => "tab".to_string(),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_ascii_lowercase().to_string(),
        0x70..=0x7B => format!("f{}", vk - 0x6F),
        _ => return Recorded::Unsupported,
    };
    let mut parts: Vec<&str> = mods(mask);
    parts.push(&key);
    Recorded::Keys(parts.join("+"))
}

/// Start or end recording. While it runs and a window of this program is in front,
/// key presses go to the recorder and reach nothing else.
pub fn record(on: bool) {
    HELD.store(0, Ordering::SeqCst);
    *RECORDED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    RECORDING.store(on, Ordering::SeqCst);
}

pub fn take_recorded() -> Option<Recorded> {
    RECORDED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Modifiers held right now while recording.
pub fn held() -> Vec<&'static str> {
    mods(HELD.load(Ordering::SeqCst))
}

/// Pure rule: is this Escape the second of a pair?
pub fn is_double(prev: u32, now: u32) -> bool {
    prev != 0 && now.wrapping_sub(prev) <= DOUBLE_ESC_MS
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32
        && RECORDING.load(Ordering::SeqCst)
        && crate::shell::foreground_is_self()
    {
        // SAFETY: for HC_ACTION on a low-level keyboard hook, lParam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.flags.0 & LLKHF_INJECTED.0 == 0 {
            let down = w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN;
            match mod_bit(k.vkCode) {
                Some(bit) if down => {
                    HELD.fetch_or(bit, Ordering::SeqCst);
                }
                Some(bit) => {
                    HELD.fetch_and(!bit, Ordering::SeqCst);
                }
                None if down => {
                    let got = combo(HELD.load(Ordering::SeqCst), k.vkCode);
                    *RECORDED.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
                }
                None => {}
            }
            return LRESULT(1);
        }
    }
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
/// False when Windows refused it: then Esc twice and the hotkey recorder do not work.
pub fn start() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: the hook lives as long as this thread's message loop, which never ends.
            unsafe {
                let module = GetModuleHandleW(None).ok();
                if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module.map(Into::into), 0).is_err()
                {
                    let _ = tx.send(false);
                    return;
                }
                let _ = tx.send(true);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            }
        });
        rx.recv().unwrap_or(false)
    })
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
    fn recorder_turns_keys_into_hotkey_text() {
        let keys = |t: &str| Recorded::Keys(t.into());
        // left ctrl, right alt
        assert_eq!(combo(0b1001, 0x20), keys("ctrl+alt+space"));
        assert_eq!(combo(1 << 6, 0x78), keys("win+f9"));
        assert_eq!(combo(1 << 4, b'K' as u32), keys("shift+k"));
        assert_eq!(combo(0, 0x1B), Recorded::Cancel);
        assert_eq!(combo(1, 0x1B), Recorded::Unsupported);
        assert_eq!(combo(1, 0xBC), Recorded::Unsupported);
        assert_eq!(mod_bit(0xA5), Some(1 << 3));
    }

    #[test]
    fn double_escape_window() {
        assert!(is_double(1000, 1900));
        assert!(!is_double(1000, 2100));
        assert!(!is_double(0, 5));
        assert!(is_double(u32::MAX - 100, 200));
    }
}
