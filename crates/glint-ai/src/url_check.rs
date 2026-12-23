use url::{Host, Url};

use crate::error::{Error, Result};

fn bad(msg: &str) -> Error {
    Error::Config(msg.into())
}

pub(crate) fn private_host(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(d) => *d == "localhost" || d.ends_with(".local"),
        Host::Ipv4(ip) => ip.is_loopback() || ip.is_private(),
        // fc00::/7 is unique-local, fe80::/10 is link-local.
        Host::Ipv6(ip) => {
            let s = ip.segments()[0];
            ip.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80
        }
    }
}

/// True when the address is this PC or the private network: the safety rules for a local model apply.
// shortcut: by address only. A public name that resolves to a private IP counts as cloud.
pub fn is_local_url(input: &str) -> bool {
    Url::parse(input.trim()).is_ok_and(|u| match u.host() {
        Some(Host::Domain(d)) => {
            let d = d.trim_end_matches('.');
            private_host(&Host::Domain(d)) || d.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => {
            ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified()
        }
        Some(Host::Ipv6(ip)) => match ip.to_ipv4_mapped() {
            Some(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            None => private_host(&Host::Ipv6(ip)) || ip.is_unspecified(),
        },
        None => false,
    })
}

/// Check a base URL and strip any pasted `/chat/completions`. Plain http only for local or private hosts.
pub fn normalize_base_url(input: &str) -> Result<String> {
    let input = input.trim();
    let url = Url::parse(input)
        .map_err(|_| bad("Enter a base URL like https://gateway.example.com/v1."))?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(bad(
            "Use a base URL without credentials, a query or a fragment.",
        ));
    }
    let host = url.host().ok_or_else(|| bad("The base URL has no host."))?;
    if url.scheme() == "http" && !private_host(&host) {
        return Err(bad(
            "Use https://. Plain http is only allowed on your own network.",
        ));
    }
    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/chat/completions").unwrap_or(path);
    if path.ends_with("/chat/completions") || input.contains(char::is_whitespace) {
        return Err(bad("Enter the base URL without spaces or repeated paths."));
    }
    let origin = url.origin().ascii_serialization();
    Ok(format!("{origin}{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes() {
        assert_eq!(
            normalize_base_url("https://a.example.com/v1/").unwrap(),
            "https://a.example.com/v1"
        );
        assert_eq!(
            normalize_base_url("https://a.example.com/v1/chat/completions").unwrap(),
            "https://a.example.com/v1"
        );
        assert_eq!(
            normalize_base_url("http://127.0.0.1:11434/v1").unwrap(),
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            normalize_base_url("http://192.168.1.5:8000").unwrap(),
            "http://192.168.1.5:8000"
        );
    }

    #[test]
    fn local_addresses() {
        for u in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:11434/v1",
            "http://127.5.5.5",
            "http://[::1]:8000/v1",
            "http://[::ffff:127.0.0.1]",
            "http://192.168.1.5:8000",
            "https://10.0.0.2/v1",
            "http://172.20.1.1",
            "http://nas.local/v1",
        ] {
            assert!(is_local_url(u), "{u}");
        }
        for u in [
            "https://api.openai.com/v1",
            "http://8.8.8.8",
            "https://172.32.0.1",
            "nonsense",
        ] {
            assert!(!is_local_url(u), "{u}");
        }
    }

    #[test]
    fn rejects() {
        assert!(normalize_base_url("http://example.com/v1").is_err());
        assert!(normalize_base_url("https://u:p@example.com").is_err());
        assert!(normalize_base_url("https://example.com/v1?x=1").is_err());
        assert!(normalize_base_url("ftp://example.com").is_err());
        assert!(normalize_base_url("nonsense").is_err());
    }
}
