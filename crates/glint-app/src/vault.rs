//! Saved secrets in Windows Credential Manager. Values never leave this file except to be typed.
//! An index entry holds the names only, because the store cannot list entries.
use glint_core::safety::{replace_secrets, valid_secret_name};
use keyring::Entry;

const SERVICE: &str = "glint-vault";
const INDEX: &str = "__index__";

fn entry(name: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, name).map_err(|_| "The key store is not available.".to_string())
}

/// Valid and not the index entry.
pub fn ok_name(name: &str) -> bool {
    valid_secret_name(name) && name != INDEX
}

pub fn list() -> Vec<String> {
    let mut v: Vec<String> = entry(INDEX)
        .ok()
        .and_then(|e| e.get_password().ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    v.sort();
    v
}

fn write_index(names: &[String]) -> Result<(), String> {
    let text = serde_json::to_string(names).map_err(|e| e.to_string())?;
    entry(INDEX)?
        .set_password(&text)
        .map_err(|_| "Could not save the secret list.".to_string())
}

pub fn save(name: &str, value: &str) -> Result<(), String> {
    if !ok_name(name) {
        return Err("Use 1 to 40 letters, digits, - or _ for the name.".into());
    }
    entry(name)?
        .set_password(value)
        .map_err(|_| "Could not save the secret.".to_string())?;
    let mut names = list();
    if !names.iter().any(|n| n == name) {
        names.push(name.to_string());
    }
    write_index(&names)
}

pub fn delete(name: &str) -> Result<(), String> {
    if ok_name(name) {
        match entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("Could not delete the secret.".into()),
        }
    }
    write_index(&list().into_iter().filter(|n| n != name).collect::<Vec<_>>())
}

/// Delete every secret and the index. Used by `--purge-credentials`.
pub fn purge() {
    for n in list() {
        if let Ok(e) = entry(&n) {
            let _ = e.delete_credential();
        }
    }
    if let Ok(e) = entry(INDEX) {
        let _ = e.delete_credential();
    }
}

fn get(name: &str) -> Option<String> {
    if !ok_name(name) {
        return None;
    }
    entry(name).ok()?.get_password().ok()
}

/// Text with every `{{secret:NAME}}` replaced by its value. Unknown name is an error.
pub fn substitute(text: &str) -> Result<String, String> {
    replace_secrets(text, |n| {
        get(n).ok_or_else(|| format!("Unknown secret {n}."))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(ok_name("bank-1") && ok_name("A_b"));
        assert!(
            !ok_name("") && !ok_name("a b") && !ok_name("__index__") && !ok_name(&"x".repeat(41))
        );
    }
}
