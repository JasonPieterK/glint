//! Update check, download and install from GitHub Releases. Blocking: do not call it inside an async runtime.
//! Nothing here downloads on its own. The caller asks for every step.
use semver::Version;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The one place the repository is named.
pub const OWNER: &str = "JasonPieterK"; // REPLACE_ME_GITHUB_OWNER
pub const REPO: &str = "glint";
const USER_AGENT: &str = "glint-updater";
const TIMEOUT: Duration = Duration::from_secs(10);
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;

#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error(msg.into()))
}

/// Error text must not carry the URL: reqwest puts it in by default.
fn net(e: reqwest::Error) -> Error {
    Error(format!("Network error: {}", e.without_url()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub page: String,
    pub assets: Vec<Asset>,
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("package version is semver")
}

/// True when `tag` (with or without a leading `v`) is a newer release than `current`.
pub fn newer(tag: &str, current: &Version) -> Option<Version> {
    Version::parse(tag.trim().trim_start_matches('v'))
        .ok()
        .filter(|v| v.pre.is_empty() && v > current)
}

/// Only GitHub hosts, only https, no user info or port.
pub fn allowed_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    matches!(
        host,
        "github.com" | "objects.githubusercontent.com" | "release-assets.githubusercontent.com"
    )
}

/// Read a SHA256SUMS file and return the hash of `name`, lowercase.
pub fn find_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

pub fn installer_name(v: &Version) -> String {
    format!("Glint-{v}-win-x64-Setup.exe")
}

fn parse_release(v: &Value, current: &Version) -> Option<Release> {
    let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    if flag("draft") || flag("prerelease") {
        return None;
    }
    let version = newer(v.get("tag_name")?.as_str()?, current)?;
    let assets = v
        .get("assets")?
        .as_array()?
        .iter()
        .filter_map(|a| {
            Some(Asset {
                name: a.get("name")?.as_str()?.into(),
                url: a.get("browser_download_url")?.as_str()?.into(),
            })
        })
        .collect();
    Some(Release {
        version,
        page: v.get("html_url")?.as_str()?.into(),
        assets,
    })
}

/// The newest stable release that is newer than the running build. `Ok(None)` also covers
/// "no releases yet" (404) and a rate limit, so callers show no error for those.
pub fn check() -> Result<Option<Release>> {
    let http = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .build()
        .map_err(net)?;
    let url = format!("https://api.github.com/repos/{OWNER}/{REPO}/releases/latest");
    let resp = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(net)?;
    match resp.status().as_u16() {
        404 | 403 | 429 => Ok(None),
        200 => Ok(parse_release(
            &resp.json::<Value>().map_err(net)?,
            &current_version(),
        )),
        s => err(format!("GitHub answered {s}.")),
    }
}

fn state_file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("Glint")
            .join("update.json"),
    )
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A clock set back counts as due, so a bad clock cannot block checks for years.
pub fn is_due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|l| now < l || now - l >= CHECK_EVERY_SECS)
}

fn last_check() -> Option<u64> {
    std::fs::read_to_string(state_file()?)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("last_check")?.as_u64())
}

/// True when the last check was over 24 hours ago, or never happened.
pub fn due() -> bool {
    is_due(last_check(), now_secs())
}

/// `check()` for the app: skipped when the user opted out or the last try was under 24 hours ago.
pub fn check_if_due(enabled: bool) -> Result<Option<Release>> {
    if !enabled || !due() {
        return Ok(None);
    }
    // Record the try first: a failing network must not retry on every start.
    if let Some(p) = state_file() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, format!("{{\"last_check\":{}}}", now_secs()));
    }
    check()
}

fn download_client() -> Result<reqwest::blocking::Client> {
    // Each redirect hop must stay on an allowed host.
    let policy = reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() < 5 && allowed_url(a.url().as_str()) {
            a.follow()
        } else {
            a.error("blocked redirect host")
        }
    });
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .redirect(policy)
        .build()
        .map_err(net)
}

fn asset<'a>(r: &'a Release, name: &str) -> Result<&'a Asset> {
    let a = r
        .assets
        .iter()
        .find(|a| a.name == name)
        .ok_or_else(|| Error(format!("Release has no {name}.")))?;
    if allowed_url(&a.url) {
        Ok(a)
    } else {
        err(format!("Refused download host for {name}."))
    }
}

/// Download the installer into `dir` and check its SHA-256 against SHA256SUMS.
/// `progress` gets (bytes so far, total when known). A mismatch deletes the file and fails.
pub fn download(
    release: &Release,
    dir: &Path,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<PathBuf> {
    let name = installer_name(&release.version);
    let (exe, sums) = (asset(release, &name)?, asset(release, "SHA256SUMS")?);
    let http = download_client()?;
    let sums_text = http
        .get(&sums.url)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .map_err(net)?;
    let want = find_sum(&sums_text, &name)
        .ok_or_else(|| Error(format!("SHA256SUMS has no valid entry for {name}.")))?;

    std::fs::create_dir_all(dir)
        .map_err(|e| Error(format!("Cannot create the download folder: {e}")))?;
    let part = dir.join(format!("{name}.part"));
    let mut resp = http
        .get(&exe.url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(net)?;
    let total = resp.content_length();
    let mut out = std::fs::File::create(&part)
        .map_err(|e| Error(format!("Cannot write the installer: {e}")))?;
    let mut hasher = Sha256::new();
    let (mut buf, mut done) = ([0u8; 64 * 1024], 0u64);
    let copied: Result<()> = loop {
        match resp.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => {
                hasher.update(&buf[..n]);
                if let Err(e) = out.write_all(&buf[..n]) {
                    break err(format!("Cannot write the installer: {e}"));
                }
                done += n as u64;
                progress(done, total);
            }
            Err(e) => break err(format!("Download failed: {e}")),
        }
    };
    drop(out);
    let got: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    if got != want {
        let _ = std::fs::remove_file(&part);
        return err("The download does not match SHA256SUMS. It was deleted.");
    }
    let path = dir.join(&name);
    std::fs::rename(&part, &path).map_err(|e| Error(format!("Cannot save the installer: {e}")))?;
    Ok(path)
}

/// Start the installer silently and detached. The caller confirmed first and exits right after.
pub fn install(path: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_none_or(|e| !e.eq_ignore_ascii_case("exe"))
    {
        return err("The installer must be an .exe file.");
    }
    std::process::Command::new(path)
        // /NOAUTOSTART leaves the Run key as it is, so an update keeps the user's choice, on or off
        .args(["/S", "/NOAUTOSTART"])
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .map(|_| ())
        .map_err(|e| Error(format!("Cannot start the installer: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn version_compare() {
        assert_eq!(newer("v0.2.0", &v("0.1.0")), Some(v("0.2.0")));
        assert_eq!(newer("0.1.1", &v("0.1.0")), Some(v("0.1.1")));
        assert_eq!(newer("v0.1.0", &v("0.1.0")), None);
        assert_eq!(newer("v0.0.9", &v("0.1.0")), None);
        assert_eq!(newer("v0.10.0", &v("0.9.0")), Some(v("0.10.0")));
        assert_eq!(newer("v1.0.0-beta.1", &v("0.1.0")), None);
        assert_eq!(newer("nightly", &v("0.1.0")), None);
    }

    #[test]
    fn sums_parse() {
        let h = "a".repeat(64);
        let sums = format!(
            "{h}  Glint-0.2.0-win-x64-Setup.exe\n{}  *other.zip\nbad  Glint-0.3.0-win-x64-Setup.exe\n",
            "B".repeat(64)
        );
        assert_eq!(find_sum(&sums, "Glint-0.2.0-win-x64-Setup.exe"), Some(h));
        assert_eq!(find_sum(&sums, "other.zip"), Some("b".repeat(64)));
        assert_eq!(find_sum(&sums, "Glint-0.3.0-win-x64-Setup.exe"), None);
        assert_eq!(find_sum(&sums, "missing.exe"), None);
    }

    #[test]
    fn host_allow_list() {
        assert!(allowed_url(
            "https://github.com/JasonPieterK/glint/releases/download/v1/x.exe"
        ));
        assert!(allowed_url("https://objects.githubusercontent.com/abc?x=1"));
        assert!(allowed_url(
            "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=a"
        ));
        assert!(!allowed_url(
            "http://release-assets.githubusercontent.com/x"
        ));
        assert!(!allowed_url(
            "https://x.release-assets.githubusercontent.com/x"
        ));
        assert!(!allowed_url(
            "https://release-assets.githubusercontent.com:444/x"
        ));
        assert!(!allowed_url("http://github.com/x"));
        assert!(!allowed_url("https://github.com.evil.com/x"));
        assert!(!allowed_url("https://evil.com/github.com/x"));
        assert!(!allowed_url("https://github.com@evil.com/x"));
        assert!(!allowed_url("https://api.github.com/x"));
    }

    #[test]
    fn release_filters() {
        let json = |extra: &str| -> Value {
            serde_json::from_str(&format!(
                r#"{{"tag_name":"v0.2.0","html_url":"https://github.com/x","assets":[{{"name":"a","browser_download_url":"https://github.com/a"}}]{extra}}}"#
            ))
            .unwrap()
        };
        assert!(parse_release(&json(""), &v("0.1.0")).is_some());
        assert!(parse_release(&json(r#","draft":true"#), &v("0.1.0")).is_none());
        assert!(parse_release(&json(r#","prerelease":true"#), &v("0.1.0")).is_none());
        assert!(parse_release(&json(""), &v("0.2.0")).is_none());
    }

    #[test]
    fn throttle() {
        assert!(is_due(None, 100));
        assert!(!is_due(Some(100), 100 + CHECK_EVERY_SECS - 1));
        assert!(is_due(Some(100), 100 + CHECK_EVERY_SECS));
        assert!(is_due(Some(500), 100));
    }
}
