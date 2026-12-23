//! Programs that the Start menu does not list: App Paths, installed-program entries, shortcuts,
//! Steam and Epic games, and as a last resort the program folders. Read at run time.
use crate::apps::{App, match_app};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// Bounds of the folder search.
const DEPTH: usize = 3;
const MAX_ENTRIES: usize = 30_000;

/// Uninstallers, updaters and helpers are not programs a person opens.
fn helper(name: &str, target: &str) -> bool {
    let file = target.rsplit('\\').next().unwrap_or(target);
    let text = format!("{name} {file}").to_lowercase();
    [
        "unins", "update", "helper", "crash", "setup", "install", "repair", "redist", "elevat",
        "service", "reporter", "uninst",
    ]
    .iter()
    .any(|w| text.contains(w))
}

fn add(out: &mut Vec<App>, name: &str, target: &str) {
    let name = name.trim();
    if !name.is_empty() && !target.is_empty() && !helper(name, target) {
        out.push(App {
            name: name.to_string(),
            id: target.to_string(),
        });
    }
}

/// The program in a DisplayIcon value such as `"C:\x\a.exe",0`. None for a plain icon file.
fn icon_exe(value: &str) -> Option<&str> {
    let v = value.trim();
    let v = v.rsplit_once(',').map_or(v, |(path, n)| {
        if n.trim().parse::<i32>().is_ok() {
            path
        } else {
            v
        }
    });
    let v = v.trim().trim_matches('"');
    v.to_lowercase().ends_with(".exe").then_some(v)
}

/// The quoted value after `"key"`. Reads Steam `.acf` files and Epic `.item` JSON.
fn field(text: &str, key: &str) -> Option<String> {
    let rest = &text[text.find(&format!("\"{key}\""))? + key.len() + 2..];
    let rest = &rest[rest.find('"')? + 1..];
    Some(rest[..rest.find('"')?].replace("\\\\", "\\"))
}

fn subkeys(root: HKEY, path: &str) -> Vec<String> {
    let mut key = HKEY::default();
    let mut out = Vec::new();
    // SAFETY: the key is closed below; the name buffer length is passed in `len`.
    unsafe {
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut key) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            let r = RegEnumKeyExW(
                key,
                i,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            );
            if r != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// A string value. An empty `value` name is the default value.
fn reg_text(root: HKEY, path: &str, value: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    let value = HSTRING::from(value);
    // SAFETY: `size` holds the byte length of `buf`.
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (r == ERROR_SUCCESS && len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

fn registry(out: &mut Vec<App>) {
    const PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    const UNINSTALL: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key in subkeys(root, PATHS) {
            if let Some(path) = reg_text(root, &format!("{PATHS}\\{key}"), "") {
                let name = key.to_lowercase();
                let name = name.strip_suffix(".exe").unwrap_or(&name);
                add(out, name, path.trim_matches('"'));
            }
        }
        for base in UNINSTALL {
            for key in subkeys(root, base) {
                let at = format!("{base}\\{key}");
                let Some(name) = reg_text(root, &at, "DisplayName") else {
                    continue;
                };
                let icon = reg_text(root, &at, "DisplayIcon");
                let exe = icon.as_deref().and_then(icon_exe).map(str::to_string);
                let exe = exe.filter(|e| !helper("", e)).or_else(|| {
                    let dir = reg_text(root, &at, "InstallLocation")?;
                    let mut found = Vec::new();
                    walk(Path::new(dir.trim_matches('"')), 0, &mut 500, &mut found);
                    match_app(&name, &found).ok().map(|a| a.id.clone())
                });
                if let Some(exe) = exe {
                    add(out, &name, &exe);
                }
            }
        }
    }
}

/// Files with one of `kinds` under `dir`, at most `depth` folders down.
fn files(dir: &Path, depth: usize, left: &mut usize, kinds: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        if *left == 0 {
            return;
        }
        *left -= 1;
        let path = e.path();
        // a link could lead anywhere, or in a circle
        match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => files(&path, depth - 1, left, kinds, out),
            Ok(t) if t.is_file() => {
                let ext = path.extension().and_then(|x| x.to_str());
                if ext.is_some_and(|x| kinds.iter().any(|k| x.eq_ignore_ascii_case(k))) {
                    out.push(path);
                }
            }
            _ => {}
        }
    }
}

fn by_file_name(paths: Vec<PathBuf>, out: &mut Vec<App>) {
    for p in paths {
        if let (Some(name), Some(target)) = (p.file_stem().and_then(|s| s.to_str()), p.to_str()) {
            add(out, name, target);
        }
    }
}

/// The exe files of one folder, one level deep.
fn walk(dir: &Path, depth: usize, left: &mut usize, out: &mut Vec<App>) {
    if dir.parent().is_none() {
        return;
    }
    let mut found = Vec::new();
    files(dir, depth.max(1), left, &["exe"], &mut found);
    by_file_name(found, out);
}

fn env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn shortcuts(out: &mut Vec<App>) {
    const MENU: &str = r"Microsoft\Windows\Start Menu\Programs";
    let dirs = [
        env("APPDATA").map(|d| d.join(MENU)),
        env("ProgramData").map(|d| d.join(MENU)),
        env("USERPROFILE").map(|d| d.join("Desktop")),
        env("OneDrive").map(|d| d.join("Desktop")),
        env("PUBLIC").map(|d| d.join("Desktop")),
    ];
    let mut found = Vec::new();
    for dir in dirs.into_iter().flatten() {
        files(&dir, DEPTH, &mut 5000, &["lnk", "url"], &mut found);
    }
    by_file_name(found, out);
}

fn games(out: &mut Vec<App>) {
    let steam = reg_text(HKEY_CURRENT_USER, r"SOFTWARE\Valve\Steam", "SteamPath");
    if let Some(steam) = steam.map(PathBuf::from) {
        let list = std::fs::read_to_string(steam.join(r"steamapps\libraryfolders.vdf"))
            .unwrap_or_default();
        let mut libs = vec![steam];
        libs.extend(
            list.split("\"path\"")
                .skip(1)
                .filter_map(|s| s.split('"').nth(1))
                .map(|s| PathBuf::from(s.replace("\\\\", "\\"))),
        );
        for lib in libs {
            let mut found = Vec::new();
            files(&lib.join("steamapps"), 0, &mut 2000, &["acf"], &mut found);
            for text in found.iter().filter_map(|p| std::fs::read_to_string(p).ok()) {
                if let (Some(name), Some(id)) = (field(&text, "name"), field(&text, "appid"))
                    && id.chars().all(|c| c.is_ascii_digit())
                {
                    add(out, &name, &format!("steam://rungameid/{id}"));
                }
            }
        }
    }
    if let Some(data) = env("ProgramData") {
        let mut found = Vec::new();
        let dir = data.join(r"Epic\EpicGamesLauncher\Data\Manifests");
        files(&dir, 0, &mut 2000, &["item"], &mut found);
        for text in found.iter().filter_map(|p| std::fs::read_to_string(p).ok()) {
            if let (Some(name), Some(id)) = (field(&text, "DisplayName"), field(&text, "AppName"))
                && id.chars().all(|c| c.is_ascii_alphanumeric())
            {
                add(
                    out,
                    &name,
                    &format!("com.epicgames.launcher://apps/{id}?action=launch&silent=true"),
                );
            }
        }
    }
}

fn program_folders() -> Vec<App> {
    let dirs = [
        env("ProgramFiles"),
        env("ProgramFiles(x86)"),
        env("LOCALAPPDATA").map(|d| d.join("Programs")),
    ];
    let mut out = Vec::new();
    for dir in dirs.into_iter().flatten() {
        walk(&dir, DEPTH, &mut { MAX_ENTRIES }, &mut out);
    }
    out
}

fn cached(cache: &Mutex<Vec<App>>, refresh: bool, read: fn() -> Vec<App>) -> Vec<App> {
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if refresh || c.is_empty() {
        *c = read();
    }
    c.clone()
}

/// Registry entries, shortcuts and games.
pub fn listed(refresh: bool) -> Vec<App> {
    static CACHE: Mutex<Vec<App>> = Mutex::new(Vec::new());
    cached(&CACHE, refresh, || {
        let mut out = Vec::new();
        registry(&mut out);
        shortcuts(&mut out);
        games(&mut out);
        out
    })
}

fn in_folders(refresh: bool) -> Vec<App> {
    static CACHE: Mutex<Vec<App>> = Mutex::new(Vec::new());
    cached(&CACHE, refresh, program_folders)
}

type Source<'a> = &'a dyn Fn(bool) -> Vec<App>;

/// The first source that has a match decides. Each is read again on a miss.
/// `Err` holds the candidates when more than one fits, and is empty when none does.
fn search(query: &str, sources: &[Source]) -> Result<App, Vec<String>> {
    for refresh in [false, true] {
        for source in sources {
            match match_app(query, &source(refresh)) {
                Ok(app) => return Ok(app.clone()),
                Err(some) if !some.is_empty() => return Err(some),
                Err(_) => {}
            }
        }
    }
    Err(Vec::new())
}

/// The program `query` names, outside the Start menu list.
pub fn find(query: &str) -> Result<App, Vec<String>> {
    search(query, &[&listed, &in_folders])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(names: &[&str]) -> Vec<App> {
        let mut out = Vec::new();
        for n in names {
            add(&mut out, n, &format!("C:\\x\\{n}.exe"));
        }
        out
    }

    #[test]
    fn helpers_are_left_out() {
        let kept = apps(&[
            "Blender",
            "unins000",
            "GoogleUpdate",
            "crashpad_handler",
            "App Helper",
            "vc_redist",
            "Setup",
        ]);
        assert_eq!(kept.len(), 1);
    }

    #[test]
    fn values_are_read() {
        assert_eq!(icon_exe("\"C:\\a b\\x.exe\",0"), Some("C:\\a b\\x.exe"));
        assert_eq!(icon_exe("C:\\x.exe"), Some("C:\\x.exe"));
        assert_eq!(icon_exe("C:\\x.ico"), None);
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"620\"\n\t\"name\"\t\t\"Portal 2\"\n}";
        assert_eq!(field(acf, "appid").as_deref(), Some("620"));
        assert_eq!(field(acf, "name").as_deref(), Some("Portal 2"));
        assert_eq!(
            field(r#"{"DisplayName": "Fortnite"}"#, "DisplayName").as_deref(),
            Some("Fortnite")
        );
    }

    #[test]
    fn sources_are_tried_in_order_with_typos_and_ambiguity() {
        let first = |_: bool| apps(&["Blender", "Krita Studio", "Krita Gemini"]);
        // the second source only shows the program after a refresh
        let second = |fresh: bool| apps(if fresh { &["Audacity"] } else { &[] });
        let hit = |q| search(q, &[&first, &second]).map(|a| a.name);
        assert_eq!(hit("blendr"), Ok("Blender".into()));
        assert_eq!(hit("audacity"), Ok("Audacity".into()));
        assert_eq!(hit("krita").unwrap_err().len(), 2);
        assert_eq!(hit("nothing here"), Err(Vec::new()));
    }
}
