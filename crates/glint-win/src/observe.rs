//! "Watch me": the user's own clicks and keys, each with the UI element it went to.
//! The hooks exist only while an [`Observer`] lives. Injected input (our own) is skipped.
use crate::uia::role_name;
use crate::{Result, fail};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// A key that waited longer than this for its lookup counts as secret: the focus may have moved.
const LATE_MS: u32 = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Element {
    /// Program name, for example `notepad.exe`.
    pub app: String,
    pub name: String,
    pub role: String,
    /// A password field, or a field that could not be checked.
    pub secret: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Click {
        el: Element,
        right: bool,
        at_ms: u32,
    },
    /// A printable character.
    Char { el: Element, c: char },
    /// A named key or a chord, in the form `input::press_chord` reads.
    Key { el: Element, chord: String },
}

enum Raw {
    Click {
        x: i32,
        y: i32,
        right: bool,
        at_ms: u32,
    },
    Char {
        c: char,
        at_ms: u32,
    },
    Key {
        chord: String,
        at_ms: u32,
    },
}

static RAW: Mutex<Option<Sender<Raw>>> = Mutex::new(None);

fn push(r: Raw) {
    if let Some(tx) = RAW.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(r);
    }
}

/// Name of a non-character key that a replay can press.
fn named(vk: u32) -> Option<String> {
    Some(match vk {
        0x08 => "backspace".into(),
        0x09 => "tab".into(),
        0x0D => "enter".into(),
        0x1B => "escape".into(),
        0x21 => "pageup".into(),
        0x22 => "pagedown".into(),
        0x23 => "end".into(),
        0x24 => "home".into(),
        0x25 => "left".into(),
        0x26 => "up".into(),
        0x27 => "right".into(),
        0x28 => "down".into(),
        0x2D => "insert".into(),
        0x2E => "delete".into(),
        0x70..=0x7B => format!("f{}", vk - 0x6F),
        _ => return None,
    })
}

/// What a key press means. `typed` is the character the layout gives, if any.
/// None for a lone modifier.
fn meaning(
    vk: u32,
    typed: Option<char>,
    [ctrl, alt, shift, win]: [bool; 4],
    at_ms: u32,
) -> Option<(Option<char>, String, u32)> {
    if matches!(vk, 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5) {
        return None;
    }
    // AltGr is ctrl+alt and still types a character
    if let Some(c) = typed
        && !win
        && ctrl == alt
        && !c.is_control()
    {
        return Some((Some(c), String::new(), at_ms));
    }
    let key = named(vk).unwrap_or_else(|| match vk {
        0x20 => "space".into(),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_ascii_lowercase().to_string(),
        _ => "?".into(),
    });
    let mut parts: Vec<&str> = [(ctrl, "ctrl"), (alt, "alt"), (shift, "shift"), (win, "win")]
        .into_iter()
        .filter_map(|(on, n)| on.then_some(n))
        .collect();
    parts.push(&key);
    Some((None, parts.join("+"), at_ms))
}

fn down(vk: VIRTUAL_KEY) -> bool {
    // SAFETY: plain key state read.
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// The character this key gives in the layout of the front window.
fn typed_char(k: &KBDLLHOOKSTRUCT) -> Option<char> {
    let mut state = [0u8; 256];
    for vk in [VK_SHIFT, VK_CONTROL, VK_MENU] {
        if down(vk) {
            state[vk.0 as usize] = 0x80;
        }
    }
    let mut out = [0u16; 4];
    // SAFETY: the buffers are valid for the call. Flag 4 leaves the keyboard state alone.
    let n = unsafe {
        state[VK_CAPITAL.0 as usize] = (GetKeyState(VK_CAPITAL.0 as i32) & 1) as u8;
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        ToUnicodeEx(k.vkCode, k.scanCode, &state, &mut out, 4, Some(layout))
    };
    (n == 1).then(|| char::from_u32(out[0] as u32)).flatten()
}

unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && (w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN) {
        // SAFETY: for HC_ACTION on a low-level keyboard hook, lParam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        // VK_PACKET is text another tool sends; it carries the injected flag
        if k.flags.0 & LLKHF_INJECTED.0 == 0 && !crate::shell::foreground_is_self() {
            let mods = [
                down(VK_CONTROL),
                down(VK_MENU),
                down(VK_SHIFT),
                down(VK_LWIN) || down(VK_RWIN),
            ];
            // SAFETY: plain tick read.
            let now = unsafe { GetTickCount() };
            match meaning(k.vkCode, typed_char(k), mods, now) {
                Some((Some(c), _, at_ms)) => push(Raw::Char { c, at_ms }),
                Some((None, chord, at_ms)) => push(Raw::Key { chord, at_ms }),
                None => {}
            }
        }
    }
    // SAFETY: passing the event on, as the hook contract asks.
    unsafe { CallNextHookEx(None, code, w, l) }
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let right = w.0 as u32 == WM_RBUTTONDOWN;
    if code == HC_ACTION as i32 && (right || w.0 as u32 == WM_LBUTTONDOWN) {
        // SAFETY: for HC_ACTION on a low-level mouse hook, lParam points to a MSLLHOOKSTRUCT.
        let m = unsafe { &*(l.0 as *const MSLLHOOKSTRUCT) };
        if m.flags & LLMHF_INJECTED == 0 {
            push(Raw::Click {
                x: m.pt.x,
                y: m.pt.y,
                right,
                at_ms: m.time,
            });
        }
    }
    // SAFETY: passing the event on, as the hook contract asks.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Name, role, program and password flag of an element. None for our own windows.
fn element(el: &IUIAutomationElement) -> Option<Element> {
    // SAFETY: COM calls on an element we own.
    unsafe {
        let pid = el.CurrentProcessId().ok()? as u32;
        if pid == std::process::id() {
            return None;
        }
        Some(Element {
            app: crate::apps::process_name(pid),
            name: el
                .CurrentName()
                .map(|b| String::from_utf16_lossy(&b))
                .unwrap_or_default(),
            role: role_name(el.CurrentControlType().map(|t| t.0).unwrap_or(0)).into(),
            secret: el.CurrentIsPassword().map_or(true, |b| b.as_bool()),
        })
    }
}

/// The control under a point: the label inside a button gives the button.
fn at_point(auto: &IUIAutomation, x: i32, y: i32) -> Option<Element> {
    // SAFETY: COM calls on interfaces we own.
    unsafe {
        let hit = auto.ElementFromPoint(POINT { x, y }).ok()?;
        let walker = auto.ControlViewWalker().ok()?;
        let mut at = Some(hit.clone());
        for _ in 0..4 {
            let Some(e) = at else { break };
            let found = element(&e)?;
            if !matches!(
                found.role.as_str(),
                "Text" | "Image" | "Pane" | "Group" | "Other"
            ) {
                return Some(found);
            }
            at = walker.GetParentElement(&e).ok();
        }
        element(&hit)
    }
}

/// The element with the keyboard. When it cannot be read, the key counts as secret.
fn focused(auto: &IUIAutomation, at_ms: u32) -> Option<Element> {
    // SAFETY: COM calls on interfaces we own.
    let found = unsafe { auto.GetFocusedElement() };
    // SAFETY: plain tick read.
    let late = unsafe { GetTickCount() }.wrapping_sub(at_ms) > LATE_MS;
    match found {
        Ok(e) => element(&e).map(|mut e| {
            e.secret |= late;
            e
        }),
        Err(_) => Some(Element {
            secret: true,
            ..Default::default()
        }),
    }
}

fn resolve(rx: Receiver<Raw>, tx: Sender<Event>) {
    // SAFETY: COM init for this thread; "already initialised" is fine.
    let auto: windows::core::Result<IUIAutomation> = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
    };
    let Ok(auto) = auto else { return };
    for raw in rx {
        let event = match raw {
            Raw::Click { x, y, right, at_ms } => {
                at_point(&auto, x, y).map(|el| Event::Click { el, right, at_ms })
            }
            Raw::Char { c, at_ms } => focused(&auto, at_ms).map(|el| Event::Char { el, c }),
            Raw::Key { chord, at_ms } => focused(&auto, at_ms).map(|el| Event::Key { el, chord }),
        };
        if let Some(e) = event
            && tx.send(e).is_err()
        {
            break;
        }
    }
}

/// Watches while it lives. Dropping it removes the hooks.
pub struct Observer {
    events: Receiver<Event>,
    thread_id: u32,
    hooks: Option<JoinHandle<()>>,
}

impl Observer {
    pub fn start() -> Result<Self> {
        let (raw_tx, raw_rx) = channel();
        let (tx, events) = channel();
        let (ready_tx, ready_rx) = channel();
        *RAW.lock().unwrap_or_else(|e| e.into_inner()) = Some(raw_tx);
        std::thread::spawn(move || resolve(raw_rx, tx));
        let hooks = std::thread::spawn(move || {
            // SAFETY: the hooks live as long as this message loop and are removed after it.
            unsafe {
                let module = GetModuleHandleW(None).ok().map(Into::into);
                let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), module, 0);
                let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
                let ok = k.is_ok() && m.is_ok();
                let _ = ready_tx.send(ok.then(|| GetCurrentThreadId()));
                if ok {
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                }
                for h in [k, m].into_iter().flatten() {
                    let _ = UnhookWindowsHookEx(h);
                }
            }
        });
        let thread_id = ready_rx
            .recv()
            .ok()
            .flatten()
            .ok_or_else(|| fail("Windows refused to let me watch the keyboard and mouse."))?;
        Ok(Self {
            events,
            thread_id,
            hooks: Some(hooks),
        })
    }

    /// Events since the last call.
    pub fn drain(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        *RAW.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // SAFETY: posting WM_QUIT to our own message thread is always valid.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.hooks.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_text_or_chords() {
        let m = |vk, c, mods| meaning(vk, c, mods, 0).map(|(c, k, _)| (c, k));
        let none = [false; 4];
        assert_eq!(m(0x41, Some('a'), none), Some((Some('a'), String::new())));
        // AltGr types, ctrl alone is a chord
        let altgr = [true, true, false, false];
        assert_eq!(m(0x45, Some('€'), altgr), Some((Some('€'), String::new())));
        let ctrl = [true, false, false, false];
        assert_eq!(m(0x53, Some('\u{13}'), ctrl), Some((None, "ctrl+s".into())));
        assert_eq!(m(0x0D, Some('\r'), none), Some((None, "enter".into())));
        assert_eq!(m(0x10, None, none), None);
        for vk in [0x08, 0x2E, 0x70, 0x25] {
            let (_, chord) = m(vk, None, none).unwrap();
            assert!(crate::input::parse_chord(&chord).is_some(), "{chord}");
        }
    }
}
