//! Global hotkey on its own message thread.
use crate::{Result, fail};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A registered hotkey. Dropping it unregisters and stops the thread.
pub struct Hotkey {
    /// One `()` per key press.
    /// Take it to wait for presses on another thread. It closes when the Hotkey drops.
    pub events: Option<Receiver<()>>,
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

/// Parse "Ctrl+Space", "Alt+Shift+K", "Win+F9" into (modifiers, virtual key).
pub fn parse_hotkey(text: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "super" => mods |= MOD_WIN,
            "space" => key = Some(VK_SPACE.0 as u32),
            "enter" => key = Some(VK_RETURN.0 as u32),
            "tab" => key = Some(VK_TAB.0 as u32),
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => {
                key = Some(p.to_ascii_uppercase().as_bytes()[0] as u32)
            }
            p if p.starts_with('f') => {
                let n: u32 = p[1..].parse().ok().filter(|n| (1..=12).contains(n))?;
                key = Some(VK_F1.0 as u32 + n - 1);
            }
            _ => return None,
        }
    }
    // a plain or Shift key taken system wide would stop the user typing it
    let typing = mods.0 & !MOD_SHIFT.0 == 0;
    key.filter(|k| !typing || (VK_F1.0 as u32..=VK_F12.0 as u32).contains(k))
        .map(|k| (mods, k))
}

/// Register the hotkey (for example "Ctrl+Space"). Fails if another app owns it.
pub fn register(text: &str) -> Result<Hotkey> {
    let (mods, vk) = parse_hotkey(text).ok_or_else(|| fail("bad hotkey text"))?;
    let (tx, events) = channel();
    let (ready_tx, ready_rx) = channel();
    let thread = std::thread::spawn(move || {
        // SAFETY: plain Win32 calls on this thread; the message loop owns the registration.
        unsafe {
            let tid = GetCurrentThreadId();
            let res = RegisterHotKey(None, 1, mods | MOD_NOREPEAT, vk);
            let failed = res.is_err();
            let _ = ready_tx.send(res.map(|_| tid));
            if failed {
                return;
            }
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY && tx.send(()).is_err() {
                    break;
                }
            }
            let _ = UnregisterHotKey(None, 1);
        }
    });
    let thread_id = ready_rx.recv().map_err(|_| fail("hotkey thread died"))??;
    Ok(Hotkey {
        events: Some(events),
        thread_id,
        thread: Some(thread),
    })
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        // SAFETY: posting WM_QUIT to our own message thread is always valid.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        // wait until the key is free again, so it can be registered anew at once
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_key_is_free_again() {
        // another program may own it; then there is nothing to check
        if let Ok(first) = register("ctrl+alt+shift+win+f11") {
            assert!(register("ctrl+alt+shift+win+f11").is_err());
            drop(first);
            assert!(register("ctrl+alt+shift+win+f11").is_ok());
        }
    }

    #[test]
    fn parses() {
        let (m, k) = parse_hotkey("Ctrl+Space").unwrap();
        assert_eq!((m, k), (MOD_CONTROL, VK_SPACE.0 as u32));
        assert_eq!(parse_hotkey("alt+shift+k").unwrap().1, b'K' as u32);
        assert_eq!(parse_hotkey("Win+F9").unwrap().1, VK_F9.0 as u32);
        assert!(parse_hotkey("Ctrl+").is_none());
        assert!(parse_hotkey("Ctrl+F13").is_none());
        assert!(parse_hotkey("a").is_none() && parse_hotkey("shift+space").is_none());
        assert!(parse_hotkey("F8").is_some());
    }
}
