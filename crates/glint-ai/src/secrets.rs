//! API keys in Windows Credential Manager (service "glint", one entry per provider id).
use keyring::Entry;

use crate::defaults::defaults;
use crate::error::{Error, Result};
use crate::types::ProviderId;
use crate::url_check::normalize_base_url;

/// Credential Manager service name.
pub const SERVICE: &str = "glint";

fn entry(id: ProviderId) -> Result<Entry> {
    Entry::new(SERVICE, id.as_str()).map_err(|e| Error::Keyring(e.to_string()))
}

/// Save a key for a provider. A custom key is bound to `base_url` and is never sent anywhere else.
pub fn save_key(id: ProviderId, key: &str, base_url: Option<&str>) -> Result<()> {
    let value = if id == ProviderId::Custom {
        let root = normalize_base_url(base_url.unwrap_or_default())?;
        format!("{root}\n{key}")
    } else {
        key.to_string()
    };
    entry(id)?
        .set_password(&value)
        .map_err(|e| Error::Keyring(e.to_string()))
}

/// Remove a saved key. A missing key is fine.
pub fn delete_key(id: ProviderId) -> Result<()> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(Error::Keyring(e.to_string())),
    }
}

/// Env var names that can hold the key, in order: the service's own name, then `GLINT_`, then `OPENSKY_`.
fn env_names(id: ProviderId) -> Vec<String> {
    match defaults(id).key_env {
        None => vec![],
        Some(_) if id == ProviderId::Custom => ["GLINT", "OPENSKY"]
            .map(|p| format!("{p}_CUSTOM_API_KEY"))
            .into(),
        Some(v) => vec![v.into(), format!("GLINT_{v}"), format!("OPENSKY_{v}")],
    }
}

/// First env var with a key: (name, value). A custom key counts only when the
/// base URL var with the same prefix names the same address.
fn env_key(
    id: ProviderId,
    base_url: Option<&str>,
    env: impl Fn(&str) -> Option<String>,
) -> Option<(String, String)> {
    env_names(id).into_iter().find_map(|name| {
        if id == ProviderId::Custom {
            let root = name.replace("API_KEY", "BASE_URL");
            let bound = normalize_base_url(&env(&root)?).ok()?;
            if normalize_base_url(base_url?).ok()? != bound {
                return None;
            }
        }
        let value = env(&name).filter(|k| !k.is_empty())?;
        Some((name, value))
    })
}

/// The name of the env var that supplies the key now. It wins over a saved key.
pub fn env_key_name(id: ProviderId, base_url: Option<&str>) -> Option<String> {
    env_key(id, base_url, |v| std::env::var(v).ok()).map(|(name, _)| name)
}

/// A saved entry, as the key to send to `base_url`. A custom entry is "root\nkey".
fn unbind(id: ProviderId, base_url: Option<&str>, stored: String) -> Option<String> {
    if id != ProviderId::Custom {
        return Some(stored);
    }
    let root = normalize_base_url(base_url?).ok()?;
    stored.strip_prefix(&format!("{root}\n")).map(String::from)
}

/// The env var first, then the saved entry. `None` when neither has a key.
pub fn resolve_key(id: ProviderId, base_url: Option<&str>) -> Result<Option<String>> {
    if let Some((_, key)) = env_key(id, base_url, |v| std::env::var(v).ok()) {
        return Ok(Some(key));
    }
    let stored = match entry(id)?.get_password() {
        Ok(k) => Some(k),
        Err(keyring::Error::NoEntry) => None,
        Err(e) => return Err(Error::Keyring(e.to_string())),
    };
    Ok(stored
        .and_then(|s| unbind(id, base_url, s))
        .filter(|k| !k.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_names_and_order() {
        let env = |v: &str| match v {
            "GLINT_OPENAI_API_KEY" => Some("g".to_string()),
            "OPENSKY_OPENAI_API_KEY" => Some("o".to_string()),
            "OPENSKY_GEMINI_API_KEY" => Some("og".to_string()),
            _ => None,
        };
        let key = |id| env_key(id, None, env).map(|k| k.1);
        assert_eq!(key(ProviderId::Openai).as_deref(), Some("g"));
        assert_eq!(key(ProviderId::Gemini).as_deref(), Some("og"));
        assert_eq!(key(ProviderId::Vercel), None);
        assert_eq!(key(ProviderId::Local), None);
    }

    #[test]
    fn custom_keys_stay_with_their_address() {
        let env = |v: &str| match v {
            "OPENSKY_CUSTOM_API_KEY" => Some("k".to_string()),
            "OPENSKY_CUSTOM_BASE_URL" => Some("https://a.example/v1/".to_string()),
            _ => None,
        };
        let id = ProviderId::Custom;
        assert!(env_key(id, Some("https://a.example/v1"), env).is_some());
        assert!(env_key(id, Some("https://b.example/v1"), env).is_none());
        assert!(env_key(id, None, env).is_none());
        let saved = || "https://a.example/v1\nk".to_string();
        assert_eq!(
            unbind(id, Some("https://a.example/v1/"), saved()).as_deref(),
            Some("k")
        );
        assert_eq!(unbind(id, Some("https://b.example/v1"), saved()), None);
        assert_eq!(unbind(id, Some("https://a.example/v1"), "old".into()), None);
    }
}
