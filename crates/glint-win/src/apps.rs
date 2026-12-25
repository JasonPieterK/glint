//! Window list, foreground window, app launch.
use crate::{Rect, Result, fail};
use std::sync::Mutex;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
    SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;
use windows::core::{HSTRING, PWSTR};

#[derive(Clone, Debug)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub pid: u32,
    /// File name of the exe, for example "notepad.exe". Empty if access is denied.
    pub process_name: String,
    pub rect: Rect,
    /// 96 means 100 percent.
    pub dpi: u32,
}

fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

/// Describe one window, or None if it has no title or is gone.
pub fn info(h: isize) -> Option<WindowInfo> {
    let w = hwnd(h);
    // SAFETY: all calls take a window handle and write only to local buffers.
    unsafe {
        let len = GetWindowTextLengthW(w);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(w, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        Some(WindowInfo {
            hwnd: h,
            title,
            pid,
            process_name: process_name(pid),
            rect: Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            dpi: GetDpiForWindow(w),
        })
    }
}

pub(crate) fn process_name(pid: u32) -> String {
    let path = process_path(pid);
    path.rsplit('\\').next().unwrap_or("").to_string()
}

/// Full path of the program file. Empty when Windows does not tell.
pub(crate) fn process_path(pid: u32) -> String {
    // SAFETY: the handle is closed on every path; the buffer length is passed in `len`.
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        if ok.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

/// The window the user is working in.
pub fn foreground() -> Option<WindowInfo> {
    // SAFETY: no arguments, returns a handle or null.
    let h = unsafe { GetForegroundWindow() };
    if h.0.is_null() {
        None
    } else {
        info(h.0 as isize)
    }
}

/// True when Windows says the program does not answer.
pub fn is_hung(h: isize) -> bool {
    // SAFETY: read-only query that accepts any handle.
    unsafe { IsHungAppWindow(hwnd(h)).as_bool() }
}

/// A window that can show pixels, titled or not.
pub struct VisibleWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub rect: Rect,
    pub hung: bool,
}

/// All visible, not minimized, non-cloaked top-level windows.
pub fn visible_windows() -> Vec<VisibleWindow> {
    handles()
        .into_iter()
        .filter_map(|h| {
            let w = hwnd(h);
            let (mut pid, mut r) = (0u32, RECT::default());
            // SAFETY: read-only queries; both out pointers are valid for the calls.
            unsafe {
                if IsIconic(w).as_bool() {
                    return None;
                }
                GetWindowThreadProcessId(w, Some(&mut pid));
                GetWindowRect(w, &mut r).ok()?;
                Some(VisibleWindow {
                    hwnd: h,
                    pid,
                    rect: Rect {
                        left: r.left,
                        top: r.top,
                        right: r.right,
                        bottom: r.bottom,
                    },
                    hung: IsHungAppWindow(w).as_bool(),
                })
            }
        })
        .collect()
}

pub fn exists(h: isize) -> bool {
    // SAFETY: read-only query; any value is accepted.
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}

/// All visible, titled, non-cloaked top-level windows.
pub fn list_windows() -> Vec<WindowInfo> {
    handles().into_iter().filter_map(info).collect()
}

fn handles() -> Vec<isize> {
    unsafe extern "system" fn each(w: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the &mut Vec we passed below and outlives the call.
        unsafe {
            let handles = &mut *(out.0 as *mut Vec<isize>);
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if IsWindowVisible(w).as_bool() && cloaked == 0 {
                handles.push(w.0 as isize);
            }
        }
        true.into()
    }
    let mut handles: Vec<isize> = Vec::new();
    // SAFETY: the callback only touches `handles`, which lives past the call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut handles as *mut _ as isize));
    }
    handles
}

/// Everyday names that go straight to the shell.
fn alias(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "calculator" | "kalkulator" => "calc",
        "file explorer" | "file manager" => "explorer",
        "settings" | "pengaturan" => "ms-settings:",
        // "Chrome Remote Desktop" must not win on the prefix.
        "chrome" | "google chrome" | "chrome browser" | "google chrome browser" => "chrome",
        _ => return None,
    })
}

/// An installed app: the Start menu name and its AppUserModelID.
#[derive(Clone, Debug)]
pub struct App {
    pub name: String,
    pub id: String,
}

/// Lowercase words of letters and digits.
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Uninstall, repair and reset entries are never opened by voice.
fn blocked(app: &App) -> bool {
    let bad = ["uninstall", "unins", "repair", "reset", "remove", "copot"];
    words(&app.name)
        .iter()
        .any(|w| bad.iter().any(|b| w.starts_with(b)))
        || app.id.to_lowercase().contains("unins")
}

/// The one app `query` names: exact, then prefix, then whole words. Spaces and case are ignored.
/// `Err` holds the candidates when more than one fits, and is empty when none does.
pub fn match_app<'a>(query: &str, apps: &'a [App]) -> std::result::Result<&'a App, Vec<String>> {
    let first = match_name(query, apps);
    if !matches!(&first, Err(some) if some.is_empty()) {
        return first;
    }
    // "ms paint" and "paint app" mean "Paint".
    let low = query.to_lowercase();
    let mut short = low.as_str();
    for p in ["ms ", "microsoft ", "windows ", "aplikasi "] {
        short = short.strip_prefix(p).unwrap_or(short);
    }
    for p in [" app", " application", " program"] {
        short = short.strip_suffix(p).unwrap_or(short);
    }
    if short == low {
        first
    } else {
        match_name(short, apps)
    }
}

fn match_name<'a>(query: &str, apps: &'a [App]) -> std::result::Result<&'a App, Vec<String>> {
    // Short forms people say.
    let query = match query.to_ascii_lowercase().as_str() {
        "vscode" | "vs code" => "visual studio code",
        _ => query,
    };
    let q = words(query);
    let joined = q.concat();
    if joined.is_empty() {
        return Err(Vec::new());
    }
    let tiers: [&dyn Fn(&App) -> bool; 3] = [
        &|a| words(&a.name).concat() == joined,
        &|a| joined.len() > 1 && words(&a.name).concat().starts_with(&joined),
        &|a| words(&a.name).windows(q.len()).any(|w| w == q),
    ];
    for (tier, fits) in tiers.iter().enumerate() {
        let mut hits: Vec<&App> = apps.iter().filter(|a| !blocked(a) && fits(a)).collect();
        // The same name twice is one choice.
        hits.sort_by_key(|a| a.name.to_lowercase());
        hits.dedup_by_key(|a| a.name.to_lowercase());
        match hits.len() {
            0 => {}
            1 => return Ok(hits[0]),
            _ if tier == 0 => return Ok(hits[0]),
            _ => return Err(hits.iter().take(5).map(|a| a.name.clone()).collect()),
        }
    }
    // One typo: only when a single app is that close.
    let mut near: Vec<&App> = apps
        .iter()
        .filter(|a| !blocked(a) && crate::near(query, &a.name))
        .collect();
    near.sort_by_key(|a| a.name.to_lowercase());
    near.dedup_by_key(|a| a.name.to_lowercase());
    match near.as_slice() {
        [one] => Ok(one),
        _ => Err(Vec::new()),
    }
}

/// True when `name` is the full name of an installed app. Spaces and case are ignored.
pub fn is_app(name: &str) -> bool {
    let joined = words(name).concat();
    let same = |a: &App| !blocked(a) && words(&a.name).concat() == joined;
    installed_apps(false).iter().any(same)
        || crate::programs::listed(false).iter().any(same)
        || crate::winman::running(name).is_some()
}

/// Up to three names that share the most letter pairs with `query`.
fn closest(query: &str, apps: &[App]) -> Vec<String> {
    let pairs = |s: &str| -> std::collections::HashSet<(char, char)> {
        let c: Vec<char> = words(s).concat().chars().collect();
        c.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let q = pairs(query);
    let mut scored: Vec<(usize, &str)> = apps
        .iter()
        .filter(|a| !blocked(a))
        .filter_map(|a| {
            let p = pairs(&a.name);
            let both = q.intersection(&p).count();
            (both > 0).then(|| (both * 200 / (q.len() + p.len()), a.name.as_str()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    scored.iter().take(3).map(|s| s.1.to_string()).collect()
}

/// Read the shell apps folder: desktop and Store apps.
fn scan() -> Result<Vec<App>> {
    fn read() -> Result<Vec<App>> {
        // SAFETY: COM is ready on this thread; each returned string is copied, then freed.
        unsafe {
            let folder: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let text = |item: &IShellItem, kind| -> Result<String> {
                let p = item.GetDisplayName(kind)?;
                let s = p.to_string();
                CoTaskMemFree(Some(p.0 as *const _));
                s.map_err(|_| fail("bad app name"))
            };
            let mut apps = Vec::new();
            loop {
                let mut next = [None];
                let mut n = 0;
                items.Next(&mut next, Some(&mut n))?;
                let Some(item) = next[0].take().filter(|_| n == 1) else {
                    return Ok(apps);
                };
                if let (Ok(name), Ok(id)) = (
                    text(&item, SIGDN_NORMALDISPLAY),
                    text(&item, SIGDN_PARENTRELATIVEPARSING),
                ) {
                    apps.push(App { name, id });
                }
            }
        }
    }
    // Own thread, so the COM mode of the caller does not matter.
    std::thread::spawn(|| {
        // SAFETY: paired with CoUninitialize on the same thread, after all COM objects drop.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let apps = read();
            CoUninitialize();
            apps
        }
    })
    .join()
    .map_err(|_| fail("app scan failed"))?
}

/// The cached app list. `refresh` reads it again.
pub fn installed_apps(refresh: bool) -> Vec<App> {
    static CACHE: Mutex<Vec<App>> = Mutex::new(Vec::new());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if refresh || cache.is_empty() {
        // A failed scan keeps the old list.
        if let Ok(apps) = scan() {
            *cache = apps;
        }
    }
    cache.clone()
}

fn shell_open(target: &str) -> Result<()> {
    // SAFETY: all strings are valid for the call; ShellExecuteW copies them.
    let r = unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from(target),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(fail(&format!("Windows did not open {target}.")))
    }
}

/// Open a web address in the named browser. Only the known browsers and http(s).
pub fn open_url_in(browser: &str, url: &str) -> Result<()> {
    let exe = match browser {
        "chrome" | "google chrome" => "chrome.exe",
        "edge" | "microsoft edge" => "msedge.exe",
        "firefox" => "firefox.exe",
        "brave" => "brave.exe",
        _ => return Err(fail(&format!("{browser} is not a known browser."))),
    };
    let web = url.starts_with("https://") || url.starts_with("http://");
    // the address is one argument: a space or quote would add more
    if !web || url.contains(|c: char| c.is_whitespace() || c == '"') {
        return Err(fail("Only http and https addresses can be opened."));
    }
    // SAFETY: all strings are valid for the call; ShellExecuteW copies them.
    let r = unsafe {
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from(exe),
            &HSTRING::from(url),
            None,
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(fail(&format!("Windows did not open {browser}.")))
    }
}

/// Launch an installed app by name, or a path, URI or program name via the shell.
pub fn launch_app(name: &str) -> Result<()> {
    if let Some(a) = alias(name) {
        return shell_open(a);
    }
    let lower = name.to_ascii_lowercase();
    // These programs act at once when they start. The stem catches a full path too.
    let file = lower.trim_end_matches(['.', ' ', '"']);
    let file = file
        .rsplit(['\\', '/', ':', '"'])
        .next()
        .unwrap_or_default();
    let stem = file.split('.').next().unwrap_or_default().trim();
    if ["logoff", "shutdown"].contains(&stem) {
        return Err(fail("Glint does not sign out or shut down the computer."));
    }
    // The shell would find an uninstaller on the program path.
    if words(name).iter().any(|w| w.starts_with("unins")) {
        return Err(fail("Glint does not open uninstallers."));
    }
    if name.contains([':', '\\', '/']) || lower.ends_with(".exe") || lower.ends_with(".msc") {
        return shell_open(name);
    }
    let mut apps = installed_apps(false);
    let mut hit = match_app(name, &apps).cloned();
    if hit.is_err() {
        apps = installed_apps(true);
        hit = match_app(name, &apps).cloned();
    }
    match hit {
        Ok(app) => shell_open(&format!("shell:AppsFolder\\{}", app.id)),
        Err(some) if !some.is_empty() => Err(fail(&format!(
            "More than one app matches {name}: {}. Say the full name.",
            some.join(", ")
        ))),
        // Not in the Start menu. Program names such as "regedit" still work.
        Err(_) => shell_open(name).or_else(|_| open_other(name, &apps)),
    }
}

/// A running window of that program, else a program found on the computer.
fn open_other(name: &str, apps: &[App]) -> Result<()> {
    if let Some(w) = crate::winman::running(name) {
        return crate::winman::show(w, crate::winman::Show::Restore);
    }
    match crate::programs::find(name) {
        Ok(app) => shell_open(&app.id),
        Err(some) if !some.is_empty() => Err(fail(&format!(
            "More than one app matches {name}: {}. Say the full name.",
            some.join(", ")
        ))),
        Err(_) => {
            let near = closest(name, apps);
            Err(fail(&if near.is_empty() {
                format!("No app named {name}.")
            } else {
                format!("No app named {name}. Closest: {}.", near.join(", "))
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(names: &[&str]) -> Vec<App> {
        names
            .iter()
            .map(|n| App {
                name: n.to_string(),
                id: n.to_string(),
            })
            .collect()
    }

    #[test]
    fn matching() {
        let list = apps(&[
            "Visual Studio Code",
            "Visual Studio Installer",
            "Word",
            "WordPad",
            "Microsoft Edge",
            "Uninstall Steam",
            "Steam",
            "Repair Zoom",
        ]);
        let hit = |q| match_app(q, &list).map(|a| a.name.as_str());
        assert_eq!(hit("visualstudiocode"), Ok("Visual Studio Code"));
        assert_eq!(hit("WORD"), Ok("Word"));
        assert_eq!(hit("wordp"), Ok("WordPad"));
        assert_eq!(hit("edge"), Ok("Microsoft Edge"));
        assert_eq!(hit("studio code"), Ok("Visual Studio Code"));
        assert_eq!(hit("vs code"), Ok("Visual Studio Code"));
        assert_eq!(hit("visual studio").unwrap_err().len(), 2);
        assert_eq!(hit("steam"), Ok("Steam"));
        assert_eq!(hit("uninstall steam"), Err(Vec::new()));
        assert_eq!(hit("zoom"), Err(Vec::new()));
        assert_eq!(hit(""), Err(Vec::new()));
        assert_eq!(hit("ms word"), Ok("Word"));
        assert_eq!(hit("microsoft wordpad"), Ok("WordPad"));
        assert_eq!(hit("steam app"), Ok("Steam"));
        assert_eq!(hit("ms uninstall steam"), Err(Vec::new()));
        assert_eq!(hit("wordpda"), Ok("WordPad"));
        assert_eq!(hit("microsoft egde"), Ok("Microsoft Edge"));
        assert_eq!(hit("sword"), Err(Vec::new()));
        assert_eq!(hit("uninstal steam"), Err(Vec::new()));
        assert!(launch_app("uninstall steam").is_err());
        assert_eq!(closest("wrod pad", &list)[0], "WordPad");
    }

    #[test]
    fn everyday_names() {
        assert_eq!(alias("Calculator"), Some("calc"));
        assert_eq!(alias("settings"), Some("ms-settings:"));
        assert_eq!(alias("notepad"), None);
        assert!(launch_app("logoff").is_err());
        assert!(launch_app("shutdown.exe").is_err());
        assert!(launch_app("C:\\Windows\\System32\\shutdown.exe").is_err());
        assert!(launch_app("c:/windows/system32/logoff.EXE.").is_err());
        // refused before anything starts
        assert!(open_url_in("notepad", "https://a.com").is_err());
        assert!(open_url_in("chrome", "file:///c:/x").is_err());
        assert!(open_url_in("chrome", "https://a.com --incognito").is_err());
    }

    /// Lists apps and resolves names. Launches nothing.
    #[test]
    #[ignore = "reads the Start menu of this PC"]
    fn list_installed() {
        let list = installed_apps(false);
        println!(
            "{} apps, {} blocked",
            list.len(),
            list.iter().filter(|a| blocked(a)).count()
        );
        for a in &list {
            println!(
                "  {}{}",
                a.name,
                if blocked(a) { "  [blocked]" } else { "" }
            );
        }
        for q in [
            "notepad",
            "edge",
            "visual studio",
            "snipping",
            "paint",
            "word",
            "nosuchapp",
        ] {
            println!("{q:?} -> {:?}", match_app(q, &list).map(|a| &a.name));
        }
        assert!(!list.is_empty());
    }
}
