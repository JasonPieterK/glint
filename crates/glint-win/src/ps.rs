//! Run one PowerShell line without a window, with a time limit. Never asks to elevate.
use crate::{Result, fail};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const NO_WINDOW: u32 = 0x0800_0000;
const LIMIT: Duration = Duration::from_secs(20);

/// The line goes in on stdin, so no argument quoting can change it.
pub fn run(line: &str) -> Result<String> {
    if line.contains(['\r', '\n']) {
        return Err(fail("Only one line can run."));
    }
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", "-"])
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| fail("PowerShell did not start."))?;
    if let Some(mut stdin) = child.stdin.take() {
        let script = format!(
            "try {{ $ErrorActionPreference='Stop'; {line} }} catch {{ $_.Exception.Message; exit 1 }}\r\nexit $LASTEXITCODE\r\n"
        );
        stdin
            .write_all(script.as_bytes())
            .map_err(|_| fail("PowerShell did not take the command."))?;
    }
    let out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut o) = out {
            let _ = (&mut o).take(16_384).read_to_end(&mut bytes);
            // drain the rest, or a long output blocks the child
            let _ = std::io::copy(&mut o, &mut std::io::sink());
        }
        String::from_utf8_lossy(&bytes).trim().to_string()
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                return Err(fail("The command took too long and was stopped."));
            }
        }
    };
    let text = reader.join().unwrap_or_default();
    match status.success() {
        true => Ok(text),
        false if text.is_empty() => Err(fail("The command failed.")),
        false => Err(fail(&text)),
    }
}
