//! Mouse and keyboard through SendInput, plus a user-activity check.
use crate::{Rect, Result, fail};
use std::mem::size_of;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Win,
}

fn send(inputs: &[INPUT]) -> Result<()> {
    // SAFETY: the slice and struct size describe valid INPUT records.
    let n = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if n as usize == inputs.len() {
        Ok(())
    } else {
        let up = still_down(&inputs[..n as usize]);
        if !up.is_empty() {
            // SAFETY: as above.
            unsafe { SendInput(&up, size_of::<INPUT>() as i32) };
        }
        Err(fail("SendInput blocked"))
    }
}

/// Key releases for the keys that `sent` pressed and did not release, last key first.
fn still_down(sent: &[INPUT]) -> Vec<INPUT> {
    let mut down: Vec<KEYBDINPUT> = Vec::new();
    for i in sent.iter().filter(|i| i.r#type == INPUT_KEYBOARD) {
        // SAFETY: the type field says that the union holds a KEYBDINPUT.
        let k = unsafe { i.Anonymous.ki };
        if k.dwFlags.contains(KEYEVENTF_KEYUP) {
            down.retain(|d| (d.wVk, d.wScan) != (k.wVk, k.wScan));
        } else {
            down.push(k);
        }
    }
    down.iter()
        .rev()
        .map(|k| key(k.wVk.0, k.wScan, k.dwFlags | KEYEVENTF_KEYUP))
        .collect()
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Map a pixel to the 0..65535 absolute range of the virtual desktop.
pub fn normalize(p: i32, origin: i32, size: i32) -> i32 {
    (((p - origin) as i64 * 65535) / (size.max(2) - 1) as i64) as i32
}

/// Move the cursor to a physical pixel on the virtual desktop.
pub fn move_to(x: i32, y: i32) -> Result<()> {
    // SAFETY: GetSystemMetrics only reads system values.
    let (ox, oy, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    send(&[mouse(flags, normalize(x, ox, w), normalize(y, oy, h), 0)])
}

/// Click at the current cursor position. `double` sends two clicks.
pub fn click(button: Button, double: bool) -> Result<()> {
    let (down, up) = match button {
        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
    };
    let mut v = vec![mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)];
    if double {
        v.extend_from_slice(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]);
    }
    send(&v)
}

/// Where the pointer goes so that the wheel reaches this window. None when minimized or empty.
pub fn scroll_anchor(r: Rect) -> Option<(i32, i32)> {
    (r.right > r.left && r.bottom > r.top && r.left > -32000)
        .then_some(((r.left + r.right) / 2, (r.top + r.bottom) / 2))
}

/// Wheel deltas for `notches`. A window reads each delta as 16 bits, so a long scroll is split.
pub fn wheel_deltas(notches: i32) -> Vec<i32> {
    const MAX: i32 = 250;
    let mut left = notches;
    std::iter::from_fn(|| {
        let n = left.clamp(-MAX, MAX);
        left -= n;
        (n != 0).then_some(n * 120)
    })
    .collect()
}

/// Scroll the window at `r`. Positive notches scroll up, or right when `sideways`.
pub fn scroll_window(r: Rect, sideways: bool, notches: i32) -> Result<()> {
    let (x, y) = scroll_anchor(r).ok_or_else(|| fail("no window to scroll"))?;
    move_to(x, y)?;
    let flags = if sideways {
        MOUSEEVENTF_HWHEEL
    } else {
        MOUSEEVENTF_WHEEL
    };
    let v: Vec<INPUT> = wheel_deltas(notches)
        .into_iter()
        .map(|d| mouse(flags, 0, 0, d))
        .collect();
    send(&v)
}

fn modifier_vk(m: Modifier) -> u16 {
    match m {
        Modifier::Ctrl => VK_CONTROL.0,
        Modifier::Alt => VK_MENU.0,
        Modifier::Shift => VK_SHIFT.0,
        Modifier::Win => VK_LWIN.0,
    }
}

/// Press a virtual key with modifiers held (down in order, up in reverse).
pub fn key_press(vk: u16, mods: &[Modifier]) -> Result<()> {
    send(&key_events(vk, mods))
}

fn key_events(vk: u16, mods: &[Modifier]) -> Vec<INPUT> {
    let ext = if is_extended(vk) {
        KEYEVENTF_EXTENDEDKEY
    } else {
        KEYBD_EVENT_FLAGS(0)
    };
    let mut v: Vec<INPUT> = mods
        .iter()
        .map(|m| key(modifier_vk(*m), 0, KEYBD_EVENT_FLAGS(0)))
        .collect();
    v.push(key(vk, 0, ext));
    v.push(key(vk, 0, ext | KEYEVENTF_KEYUP));
    v.extend(
        mods.iter()
            .rev()
            .map(|m| key(modifier_vk(*m), 0, KEYEVENTF_KEYUP)),
    );
    v
}

/// Navigation keys need the extended flag, or Windows reads them as numpad keys.
fn is_extended(vk: u16) -> bool {
    [
        VK_INSERT, VK_DELETE, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_LEFT,
        VK_RIGHT, VK_LWIN,
    ]
    .iter()
    .any(|k| k.0 == vk)
}

fn key_vk(name: &str) -> Option<u16> {
    let f = |n: u16| VK_F1.0 + n - 1;
    Some(match name {
        "enter" | "return" => VK_RETURN.0,
        "escape" | "esc" => VK_ESCAPE.0,
        "tab" => VK_TAB.0,
        "space" | "spacebar" => VK_SPACE.0,
        "backspace" => VK_BACK.0,
        "delete" | "del" => VK_DELETE.0,
        "insert" => VK_INSERT.0,
        "home" => VK_HOME.0,
        "end" => VK_END.0,
        "pageup" => VK_PRIOR.0,
        "pagedown" => VK_NEXT.0,
        "up" => VK_UP.0,
        "down" => VK_DOWN.0,
        "volumeup" => VK_VOLUME_UP.0,
        "volumedown" => VK_VOLUME_DOWN.0,
        "plus" => VK_OEM_PLUS.0,
        "minus" => VK_OEM_MINUS.0,
        "volumemute" => VK_VOLUME_MUTE.0,
        "playpause" => VK_MEDIA_PLAY_PAUSE.0,
        "left" => VK_LEFT.0,
        "right" => VK_RIGHT.0,
        n if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() => {
            n.to_ascii_uppercase().as_bytes()[0] as u16
        }
        n if n.starts_with('f') => f(n[1..]
            .parse::<u16>()
            .ok()
            .filter(|n| (1..=12).contains(n))?),
        _ => return None,
    })
}

/// Read a chord such as `ctrl+l`, `meta+d` or `enter` into a key and its modifiers.
pub fn parse_chord(chord: &str) -> Option<(u16, Vec<Modifier>)> {
    let (mut mods, mut key) = (Vec::new(), None);
    for part in chord.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" | "primary" => mods.push(Modifier::Ctrl),
            "alt" | "option" => mods.push(Modifier::Alt),
            "shift" => mods.push(Modifier::Shift),
            "meta" | "win" | "windows" | "super" | "cmd" | "command" => mods.push(Modifier::Win),
            k => {
                if key.is_some() {
                    return None;
                }
                key = Some(key_vk(k)?);
            }
        }
    }
    match (key, mods.as_slice()) {
        (Some(k), _) => Some((k, mods)),
        // a lone Windows key press
        (None, [Modifier::Win]) => Some((VK_LWIN.0, Vec::new())),
        _ => None,
    }
}

/// Press a chord by name. `minimizewindow` and `lockscreen` call Windows, since no
/// single injected chord does either one.
pub fn press_chord(chord: &str) -> Result<()> {
    match chord {
        // SAFETY: ShowWindow accepts any handle, including a null one.
        "minimizewindow" => unsafe {
            let _ = ShowWindow(GetForegroundWindow(), SW_MINIMIZE);
            return Ok(());
        },
        // SAFETY: no arguments; failure comes back as Err.
        "lockscreen" => return unsafe { LockWorkStation() },
        _ => {}
    }
    let (vk, mods) = parse_chord(chord).ok_or_else(|| fail("unknown key chord"))?;
    key_press(vk, &mods)
}

/// Type unicode text, one UTF-16 unit at a time.
pub fn type_text(text: &str) -> Result<()> {
    let v: Vec<INPUT> = text
        .encode_utf16()
        .flat_map(|u| {
            [
                key(0, u, KEYEVENTF_UNICODE),
                key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]
        })
        .collect();
    if v.is_empty() { Ok(()) } else { send(&v) }
}

/// True if the user touched keyboard or mouse in the last `ms` milliseconds.
/// Our own SendInput calls also count, so check it before sending, not after.
pub fn user_active_since(ms: u32) -> bool {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: info is a valid LASTINPUTINFO with cbSize set.
    unsafe {
        if !GetLastInputInfo(&mut info).as_bool() {
            return false;
        }
        GetTickCount().wrapping_sub(info.dwTime) < ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        assert_eq!(
            parse_chord("ctrl+l"),
            Some((b'L' as u16, vec![Modifier::Ctrl]))
        );
        assert_eq!(
            parse_chord("meta+d"),
            Some((b'D' as u16, vec![Modifier::Win]))
        );
        assert_eq!(parse_chord("enter"), Some((VK_RETURN.0, vec![])));
        assert_eq!(parse_chord("ctrl+shift+f5").unwrap().0, VK_F1.0 + 4);
        assert_eq!(parse_chord("meta"), Some((VK_LWIN.0, vec![])));
        assert!(
            parse_chord("ctrl+").is_none()
                && parse_chord("a+b").is_none()
                && parse_chord("f13").is_none()
        );
    }

    #[test]
    fn a_cut_chord_releases_what_it_pressed() {
        let all = key_events(b'L' as u16, &[Modifier::Ctrl, Modifier::Shift]);
        let released = |n: usize| -> Vec<u16> {
            still_down(&all[..n])
                .iter()
                .map(|i| {
                    // SAFETY: still_down gives keyboard records only.
                    let k = unsafe { i.Anonymous.ki };
                    assert!(k.dwFlags.contains(KEYEVENTF_KEYUP));
                    k.wVk.0
                })
                .collect()
        };
        let (ctrl, shift) = (VK_CONTROL.0, VK_SHIFT.0);
        assert_eq!(released(0), []);
        assert_eq!(released(1), [ctrl]);
        assert_eq!(released(3), [b'L' as u16, shift, ctrl]);
        assert_eq!(released(4), [shift, ctrl]);
        assert_eq!(released(5), [ctrl]);
        assert_eq!(released(6), []);
    }

    #[test]
    fn scrolls_the_front_window() {
        let r = |left, right| Rect {
            left,
            top: 0,
            right,
            bottom: 100,
        };
        assert_eq!(scroll_anchor(r(-1920, -920)), Some((-1420, 50)));
        assert_eq!(scroll_anchor(r(-32000, -31840)), None);
        assert_eq!(scroll_anchor(r(5, 5)), None);
        assert_eq!(wheel_deltas(-3), [-360]);
        assert_eq!(wheel_deltas(501), [30000, 30000, 120]);
    }

    #[test]
    fn normalizes() {
        assert_eq!(normalize(0, 0, 1920), 0);
        assert_eq!(normalize(1919, 0, 1920), 65535);
        assert_eq!(normalize(-1920, -1920, 3840), 0);
    }
}
