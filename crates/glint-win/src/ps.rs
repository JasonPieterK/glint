//! Run one PowerShell line without a window, with a time limit. Never asks to elevate.
//! Also the wait that every child process of a job uses, so Stop can end it.
use crate::{Result, fail};
use std::cell::RefCell;
use std::io::{Read, Write};
use std::os::windows::io::AsHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const NO_WINDOW: u32 = 0x0800_0000;
const LIMIT: Duration = Duration::from_secs(20);
/// Bytes of output that go back to the caller.
const KEEP: usize = 16_384;

type Stop = Box<dyn Fn() -> bool>;

thread_local! {
    static STOP: RefCell<Option<Stop>> = const { RefCell::new(None) };
}

/// The stop check for every `run` on this thread, until the next call.
pub fn set_stop(stop: Option<Stop>) {
    STOP.set(stop);
}

/// Wait for `child`. It is killed when `stop` says so or after `limit`.
pub fn wait(child: &mut Child, limit: Duration, stop: impl Fn() -> bool) -> Result<ExitStatus> {
    let start = Instant::now();
    let why = loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            _ if stop() => break "Stopped",
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            _ => break "The command took too long and was stopped.",
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(fail(why))
}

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
    // before the line goes in, so whatever it starts is in the tree
    let tree = crate::job::Tree::new(child.as_handle());
    if let Some(mut stdin) = child.stdin.take() {
        let script = format!(
            "try {{ $ErrorActionPreference='Stop'; {line} }} catch {{ $_.Exception.Message; exit 1 }}\r\nexit $LASTEXITCODE\r\n"
        );
        stdin
            .write_all(script.as_bytes())
            .map_err(|_| fail("PowerShell did not take the command."))?;
    }
    let out = child.stdout.take();
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let kept = bytes.clone();
    let reader = std::thread::spawn(move || {
        let Some(mut out) = out else { return };
        let mut buf = [0; 4096];
        // read past the kept part too, or a long output blocks the child
        while let Ok(n @ 1..) = out.read(&mut buf) {
            let mut kept = kept.lock().unwrap_or_else(|e| e.into_inner());
            let room = KEEP.saturating_sub(kept.len()).min(n);
            kept.extend_from_slice(&buf[..room]);
        }
    });
    let status = wait(&mut child, LIMIT, || {
        STOP.with_borrow(|s| s.as_ref().is_some_and(|stop| stop()))
    })
    .inspect_err(|_| {
        if let Some(tree) = &tree {
            tree.kill();
        }
    })?;
    // a program that the line started can hold the pipe open for as long as it runs
    let end = Instant::now() + Duration::from_millis(300);
    while !reader.is_finished() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    let bytes = bytes.lock().unwrap_or_else(|e| e.into_inner());
    let text = String::from_utf8_lossy(&bytes).trim().to_string();
    match status.success() {
        true => Ok(text),
        false if text.is_empty() => Err(fail("The command failed.")),
        false => Err(fail(&text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run `line` and ask for a stop after `ms`. Gives the error and the time from the request.
    fn stopped(line: &str, ms: u64) -> (String, Duration) {
        let at = Instant::now() + Duration::from_millis(ms);
        set_stop(Some(Box::new(move || Instant::now() >= at)));
        let err = run(line).unwrap_err().message();
        set_stop(None);
        (err, Instant::now().saturating_duration_since(at))
    }

    #[test]
    fn stop_ends_a_long_line_and_what_it_started() {
        let file = std::env::temp_dir().join(format!("glint-ps-{}", std::process::id()));
        let line = format!(
            "cmd /c \"ping -n 5 127.0.0.1 >nul & echo late>{}\"",
            file.display()
        );
        let (err, took) = stopped(&line, 2000);
        assert_eq!(err, "Stopped");
        assert!(took < Duration::from_millis(500), "{took:?}");
        // a surviving cmd would write the file after about four seconds
        std::thread::sleep(Duration::from_secs(5));
        let late = file.exists();
        std::fs::remove_file(file).ok();
        assert!(!late);
    }

    #[test]
    fn a_line_still_gives_its_output_and_errors() {
        assert_eq!(run("'a' + 'b'").unwrap(), "ab");
        assert!(
            run("throw 'bad thing'")
                .unwrap_err()
                .message()
                .contains("bad thing")
        );
    }

    #[test]
    fn wait_has_a_limit() {
        let mut child = Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let err = wait(&mut child, Duration::from_millis(100), || false).unwrap_err();
        assert!(err.message().contains("too long"));
        assert!(child.try_wait().unwrap().is_some());
    }
}
