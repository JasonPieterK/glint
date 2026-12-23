//! One-time Codex CLI install, from the same pinned npm release the original app used.
//! Nothing here runs unless the app calls `install_codex` after the user agrees.
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use futures_util::StreamExt;
use sha2::{Digest, Sha512};

use crate::error::{Error, Result};

const VERSION: &str = "0.178.0";
const REGISTRY: &str = "https://registry.npmjs.org/@openai/codex/-/";
const PROGRAM: &str = "codex.exe";
/// Codex calls desktop tools through a second executable from the same package.
const HOST: &str = "codex-code-mode-host.exe";

/// Release facts: (npm platform suffix, target triple, byte size, sha512 as base64).
fn build() -> Option<(&'static str, &'static str, u64, &'static str)> {
    match std::env::consts::ARCH {
        "x86_64" => Some((
            "win32-x64",
            "x86_64-pc-windows-msvc",
            169_649_929,
            "/U9I4O4fMDw6NHxvFhgtWnE0LVnQHIOz/dE8ktVFCH/K6dE/3AeDTa2/02KJ9/Itle7zxIyTjYepypJJmLnzAg==",
        )),
        "aarch64" => Some((
            "win32-arm64",
            "aarch64-pc-windows-msvc",
            157_676_187,
            "Jjm78BUZa0emHO1MzFsmj/8M+rsmyUWcBvBJwILosu0CIqCZ894YyxEAI7Z/8a7Eebd1RgUgLJ8yNPoKOhfxCA==",
        )),
        _ => None,
    }
}

fn root_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Glint").join("codex"))
}

fn is_file(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn ready(dir: &Path) -> Option<PathBuf> {
    (is_file(&dir.join(PROGRAM)) && is_file(&dir.join(HOST))).then(|| dir.join(PROGRAM))
}

/// The installed `codex.exe`, if `install_codex` ran before.
pub fn installed_codex() -> Option<PathBuf> {
    ready(&root_dir()?.join(VERSION))
}

fn fail(msg: &str) -> Error {
    Error::Process(msg.into())
}

/// Read one regular file out of a tar stream. Archive names never become paths.
fn extract_tar(tar: impl Read, wanted: &str, out: &Path) -> Result<()> {
    let mut tar = tar;
    let changed = || fail("The Codex download changed. Try again.");
    loop {
        let mut h = [0u8; 512];
        if tar.read_exact(&mut h).is_err() {
            return Err(changed());
        }
        if h.iter().all(|&b| b == 0) {
            continue;
        }
        let text = |a: usize, b: usize| {
            String::from_utf8_lossy(&h[a..b])
                .split('\0')
                .next()
                .unwrap_or_default()
                .to_string()
        };
        let size = u64::from_str_radix(text(124, 136).trim(), 8).map_err(|_| changed())?;
        if size > 2_000_000_000 {
            return Err(changed());
        }
        let prefix = text(345, 500);
        let name = if prefix.is_empty() {
            text(0, 100)
        } else {
            format!("{prefix}/{}", text(0, 100))
        };
        let regular = matches!(h[156], b'0' | 0);
        let padding = (512 - size % 512) % 512;
        if name == wanted && regular && size > 0 {
            let part = out.with_extension("new");
            let _ = fs::remove_file(&part);
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&part)
                .map_err(|_| fail("Could not write the Codex files."))?;
            let copied = io::copy(&mut (&mut tar).take(size), &mut f).map_err(|_| changed())?;
            f.flush().ok();
            drop(f);
            if copied != size {
                let _ = fs::remove_file(&part);
                return Err(changed());
            }
            fs::rename(&part, out).map_err(|_| fail("Could not write the Codex files."))?;
            return Ok(());
        }
        io::copy(&mut (&mut tar).take(size + padding), &mut io::sink()).map_err(|_| changed())?;
    }
}

/// Download `url`, check size and SHA-512, then unpack both executables into `dir`.
pub(crate) async fn install_from(
    dir: &Path,
    url: &str,
    target: &str,
    size: u64,
    digest_b64: &str,
    mut progress: impl FnMut(u64, u64) + Send,
) -> Result<PathBuf> {
    if let Some(p) = ready(dir) {
        return Ok(p);
    }
    fs::create_dir_all(dir).map_err(|_| fail("Could not create the Codex folder."))?;
    let archive = dir.join("connector.tgz");
    let _ = fs::remove_file(&archive);
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .build()?;
    let resp = http.get(url).send().await?;
    if !resp.status().is_success() {
        return Err(fail("The Codex download failed. Try again."));
    }
    let mut file =
        fs::File::create(&archive).map_err(|_| fail("Could not write the Codex files."))?;
    let (mut hash, mut have) = (Sha512::new(), 0u64);
    let mut body = resp.bytes_stream();
    let result: Result<()> = async {
        loop {
            // Give up when nothing arrives for half a minute, not on a slow line.
            let Some(chunk) = tokio::time::timeout(Duration::from_secs(30), body.next())
                .await
                .map_err(|_| fail("The Codex download stalled."))?
            else {
                break;
            };
            let chunk = chunk.map_err(|_| fail("The Codex download stopped. Try again."))?;
            have += chunk.len() as u64;
            if have > size {
                return Err(fail("The Codex download changed. Try again."));
            }
            hash.update(&chunk);
            file.write_all(&chunk)
                .map_err(|_| fail("Could not write the Codex files."))?;
            progress(have, size);
        }
        Ok(())
    }
    .await;
    drop(file);
    let checked = result.and_then(|()| {
        let ok = have == size && B64.encode(hash.finalize()) == digest_b64;
        ok.then_some(()).ok_or_else(|| {
            fail("The Codex download did not match its checksum. Nothing was installed.")
        })
    });
    if let Err(e) = checked {
        let _ = fs::remove_file(&archive);
        return Err(e);
    }
    let dir2 = dir.to_path_buf();
    let (archive2, target) = (archive.clone(), target.to_string());
    let unpacked = tokio::task::spawn_blocking(move || -> Result<()> {
        for name in [HOST, PROGRAM] {
            let tgz = fs::File::open(&archive2)
                .map_err(|_| fail("Could not read the Codex download."))?;
            extract_tar(
                flate2::read::GzDecoder::new(tgz),
                &format!("package/vendor/{target}/bin/{name}"),
                &dir2.join(name),
            )?;
        }
        Ok(())
    })
    .await
    .map_err(|_| fail("The Codex install stopped."))?;
    let _ = fs::remove_file(&archive);
    unpacked?;
    // Older versions are no longer used.
    if let Some(parent) = dir.parent() {
        for e in fs::read_dir(parent).into_iter().flatten().flatten() {
            if e.path() != dir {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    ready(dir).ok_or_else(|| fail("The Codex install is incomplete."))
}

/// Download and install the pinned Codex CLI. `progress` gets (bytes so far, total).
/// Call it only after the user agrees. Returns the path to `codex.exe`.
pub async fn install_codex(progress: impl FnMut(u64, u64) + Send) -> Result<PathBuf> {
    let (npm, target, size, digest) =
        build().ok_or_else(|| fail("This computer type is not supported by the Codex CLI."))?;
    let dir = root_dir()
        .ok_or_else(|| fail("Could not find the Glint data folder."))?
        .join(VERSION);
    let url = format!("{REGISTRY}codex-{VERSION}-{npm}.tgz");
    install_from(&dir, &url, target, size, digest, progress).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    fn entry(name: &str, body: &[u8]) -> Vec<u8> {
        let mut h = vec![0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[124..135].copy_from_slice(format!("{:011o}", body.len()).as_bytes());
        h[156] = b'0';
        let mut v = h;
        v.extend_from_slice(body);
        v.resize(v.len() + (512 - body.len() % 512) % 512, 0);
        v
    }

    fn tgz() -> Vec<u8> {
        let mut tar = entry("package/other.txt", b"x");
        tar.extend(entry(
            "package/vendor/t/bin/codex-code-mode-host.exe",
            b"host",
        ));
        tar.extend(entry("package/vendor/t/bin/codex.exe", b"cli"));
        tar.extend(vec![0u8; 1024]);
        let mut e = GzEncoder::new(vec![], Compression::fast());
        e.write_all(&tar).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn extracts_only_the_wanted_file() {
        let dir = std::env::temp_dir().join(format!("glint-tar-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let out = dir.join("codex.exe");
        extract_tar(
            flate2::read::GzDecoder::new(&tgz()[..]),
            "package/vendor/t/bin/codex.exe",
            &out,
        )
        .unwrap();
        assert_eq!(fs::read(&out).unwrap(), b"cli");
        assert!(
            extract_tar(
                flate2::read::GzDecoder::new(&tgz()[..]),
                "package/missing",
                &dir.join("m")
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn digest_of_empty_input_is_stable() {
        // Guards the base64 encoding used for the pinned release digests.
        assert!(
            B64.encode(Sha512::new().finalize())
                .starts_with("z4PhNX7vuL3x")
        );
    }

    async fn serve_once(body: Vec<u8>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/c.tgz", l.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).await;
            let head = format!(
                "HTTP/1.1 200 OK{0}Content-Length: {1}{0}Connection: close{0}{0}",
                "\r\n",
                body.len()
            );
            s.write_all(head.as_bytes()).await.unwrap();
            s.write_all(&body).await.unwrap();
        });
        url
    }

    #[tokio::test]
    async fn installs_after_checksum_and_rejects_a_bad_one() {
        let body = tgz();
        let digest = B64.encode(Sha512::digest(&body));
        let dir = std::env::temp_dir()
            .join(format!("glint-inst-{}", std::process::id()))
            .join(VERSION);
        let bad = install_from(
            &dir,
            &serve_once(body.clone()).await,
            "t",
            body.len() as u64,
            "AAAA",
            |_, _| {},
        )
        .await;
        assert!(bad.is_err() && !dir.join("codex.exe").exists());
        let mut seen = 0;
        let p = install_from(
            &dir,
            &serve_once(body.clone()).await,
            "t",
            body.len() as u64,
            &digest,
            |n, _| seen = n,
        )
        .await
        .unwrap();
        assert_eq!(fs::read(p).unwrap(), b"cli");
        assert_eq!(seen, body.len() as u64);
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }
}
