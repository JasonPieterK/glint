//! Shared pieces of the extra windows: config handle and shell open.
use glint_core::config::Config;
use std::sync::{Arc, Mutex};

/// One config shared by the app and the extra windows.
pub type SharedConfig = Arc<Mutex<Config>>;

/// Never hold the lock across a long call: a poisoned lock still gives the data.
pub fn lock(c: &SharedConfig) -> std::sync::MutexGuard<'_, Config> {
    c.lock().unwrap_or_else(|e| e.into_inner())
}

/// Open an address or folder with the Windows shell. No shell string is built.
pub fn open_with_shell(target: &str) {
    let _ = std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", target])
        .spawn();
}
