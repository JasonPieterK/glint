//! Append-only log of what Glint did: %APPDATA%\Glint\actions.log. No screenshots, no secret values.
use glint_core::errors::{CRASH, GlintError};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const MAX_BYTES: u64 = 5 * 1024 * 1024;
const MAX_CRASH_BYTES: u64 = 256 * 1024;

pub struct ActionLog {
    path: PathBuf,
    lock: Mutex<()>,
}

/// UTC time as `2026-12-21T10:00:00Z` from Unix seconds.
pub fn utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86400) as i64, secs % 86400);
    // civil-from-days, Howard Hinnant's algorithm
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// One field: no tabs or line breaks, at most 200 characters.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(200)
        .collect()
}

/// Typed text goes to the log as a length only: `type x` at the start, or quoted in a message.
fn redact(s: &str) -> String {
    let length = |t: &str| format!("type ({} chars)", t.chars().count());
    if let Some(typed) = s.strip_prefix("type ") {
        return length(typed);
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("\"type ") {
        out.push_str(&rest[..=i]);
        let typed = &rest[i + 6..];
        let end = typed.find('"').unwrap_or(typed.len());
        out.push_str(&length(&typed[..end]));
        rest = &typed[end..];
    }
    out + rest
}

/// Web addresses keep only scheme, host and path: a query can hold a search or a token.
fn strip_urls(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("://") {
        let (before, after) = rest.split_at(i + 3);
        out.push_str(before);
        let end = after
            .find(|c: char| c.is_whitespace() || "\"'<>`".contains(c))
            .unwrap_or(after.len());
        let (url, tail) = after.split_at(end);
        let url = url.split(['?', '#']).next().unwrap_or_default();
        let (authority, path) = url.split_at(url.find(['/', '\\']).unwrap_or(url.len()));
        let host = authority.rsplit('@').next().unwrap_or_default();
        // a colon inside [..] belongs to an IPv6 address
        let host = match host.rfind(':') {
            Some(colon) if !host[colon..].contains(']') => &host[..colon],
            _ => host,
        };
        out.push_str(host);
        out.push_str(path);
        rest = tail;
    }
    out + rest
}

pub fn format_line(
    secs: u64,
    cmd: &str,
    window: &str,
    risk: &str,
    mode: &str,
    result: &str,
) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}",
        utc(secs),
        clean(&strip_urls(&redact(cmd))),
        clean(window),
        risk,
        mode,
        clean(&strip_urls(&redact(result)))
    )
}

/// Move a log that reached `max` bytes to `<name>.1`, replacing the old copy.
pub fn rotate_if_big(path: &std::path::Path, max: u64) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= max) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(path, old);
    }
}

/// Write each panic to `crash.log` next to the action log, also one that a job survives.
pub fn log_panics() {
    let path = crate::config::data_dir().join("crash.log");
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_crash(&path, info.location(), MAX_CRASH_BYTES);
        before(info);
    }));
}

/// The place only. The panic message can quote user text, so it stays out.
fn write_crash(path: &std::path::Path, at: Option<&std::panic::Location<'_>>, max: u64) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let at = at.map_or("unknown place".to_string(), ToString::to_string);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    rotate_if_big(path, max);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let thread = std::thread::current();
        let _ = writeln!(
            f,
            "{}\t{CRASH}\tglint {}\t{}\t{}",
            utc(secs),
            env!("CARGO_PKG_VERSION"),
            thread.name().unwrap_or("unnamed"),
            clean(&at)
        );
    }
}

impl ActionLog {
    pub fn new() -> Self {
        Self {
            path: crate::config::data_dir().join("actions.log"),
            lock: Mutex::new(()),
        }
    }

    /// `cmd` must hold secrets as `{{secret:NAME}}` only.
    pub fn action(&self, cmd: &str, window: &str, risk: &str, mode: &str, result: &str) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let line = format_line(secs, cmd, window, risk, mode, result);
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        rotate_if_big(&self.path, MAX_BYTES);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
        {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// What the user said, without the text to type, passwords, keys or long numbers.
pub fn heard(line: &str) -> String {
    const CUT: [&str; 8] = [
        "type", "ketik", "say", "password", "sandi", "pin", "otp", "token",
    ];
    let mut out = Vec::new();
    for word in line.split_whitespace() {
        let digits = word.chars().filter(char::is_ascii_digit).count();
        if digits >= 6 || word.starts_with("sk-") {
            out.push("...");
            continue;
        }
        out.push(word);
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        if CUT.iter().any(|c| bare.eq_ignore_ascii_case(c)) {
            out.push("...");
            break;
        }
    }
    out.join(" ")
}

/// The variant name only, so no argument reaches the log.
pub fn kind(value: &impl std::fmt::Debug) -> String {
    format!("{value:?}")
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One line about a command: what was heard, or how it ended.
pub fn note(what: &str, result: &str) {
    ActionLog::new().action(what, "", "Other", "", result);
}

/// One line about an error: its code and the cause.
pub fn error(what: &str, e: &GlintError) {
    note(what, &format!("{} {}", e.id(), e.cause));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_and_line() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_782_000_000), "2026-06-21T00:00:00Z");
        let l = format_line(0, "open x\n", "Notepad", "Other", "auto", "ok");
        assert_eq!(l.split('\t').count(), 6);
        assert!(!l.contains('\n'));
        let l = format_line(0, "type to uncle paulus: I'm late", "", "Other", "", "ok");
        assert!(l.contains("type (25 chars)") && !l.contains("late"), "{l}");
        let stopped = "I stopped: \"type apple.com\" would repeat on the same screen.";
        let l = format_line(0, "ended", "", "Other", "", stopped);
        assert!(
            l.contains("\"type (9 chars)\" would") && !l.contains("apple"),
            "{l}"
        );
    }

    #[test]
    fn hides_secrets() {
        assert_eq!(heard("open paint"), "open paint");
        assert_eq!(heard("type my secret words"), "type ...");
        assert_eq!(heard("password: hunter2 now"), "password: ...");
        assert_eq!(heard("card 4111111111111111"), "card ...");
        assert_eq!(kind(&Some("x")), "Some");
    }

    #[test]
    fn addresses_lose_everything_after_the_path() {
        for (raw, want) in [
            (
                "open https://a.com/search?q=my+secret in chrome",
                "open https://a.com/search in chrome",
            ),
            (
                "open https://me:pw@a.com:8443/x#tok",
                "open https://a.com/x",
            ),
            ("open http://[::1]:80/x?y", "open http://[::1]/x"),
            ("open https://a.com?t=1", "open https://a.com"),
            (
                "iwr 'https://a.com/x?t=1' 'https://b.com/?k=2'",
                "iwr 'https://a.com/x' 'https://b.com/'",
            ),
            ("press ctrl+l", "press ctrl+l"),
        ] {
            assert_eq!(strip_urls(raw), want);
        }
        let failed = "No page at https://a.com/x?token=abc";
        let l = format_line(0, "open https://a.com/x?token=abc", "", "Other", "", failed);
        assert!(!l.contains("abc") && l.contains("https://a.com/x"), "{l}");
    }

    #[test]
    fn a_crash_leaves_one_bounded_line() {
        let dir = std::env::temp_dir().join(format!("glint-crash-{}", std::process::id()));
        let path = dir.join("crash.log");
        let here = std::panic::Location::caller();
        write_crash(&path, Some(here), 10);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("actionlog.rs:") && text.contains(CRASH) && text.lines().count() == 1,
            "{text}"
        );
        write_crash(&path, Some(here), 10);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        assert!(dir.join("crash.log.1").exists());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rotates() {
        let p = std::env::temp_dir().join(format!("glint-log-{}.log", std::process::id()));
        std::fs::write(&p, "x".repeat(100)).unwrap();
        rotate_if_big(&p, 50);
        assert!(!p.exists());
        let mut old = p.as_os_str().to_owned();
        old.push(".1");
        assert!(std::path::Path::new(&old).exists());
        std::fs::remove_file(old).ok();
    }
}
