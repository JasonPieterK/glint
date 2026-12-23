//! Catch a key pasted into the wrong provider before the first request fails.
use crate::types::ProviderId;

/// A key that probably belongs elsewhere. Show `message`; `suggested` is the provider it matches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub message: String,
    pub suggested: Option<ProviderId>,
}

fn wrong(message: &str, suggested: Option<ProviderId>) -> Option<Warning> {
    Some(Warning {
        message: message.into(),
        suggested,
    })
}

/// Check a key's prefix against the provider it was entered for. `None` means no problem found.
pub fn check_key(id: ProviderId, key: &str) -> Option<Warning> {
    use ProviderId::*;
    let key = key.trim();
    let custom = id == Custom;
    if id != Trustedrouter && !custom && key.starts_with("sk-tr-v1-") {
        return wrong(
            "This looks like a TrustedRouter key. Choose TrustedRouter for it.",
            Some(Trustedrouter),
        );
    }
    if id != Vercel && !custom && (key.starts_with("vck_") || key.starts_with("vck-")) {
        return wrong(
            "This looks like a Vercel AI Gateway key. Choose Vercel AI Gateway for it.",
            Some(Vercel),
        );
    }
    if id == Vercel
        && ["sk-", "AIza", "AQ.", "vcp_"]
            .iter()
            .any(|p| key.starts_with(p))
    {
        return wrong("Vercel AI Gateway needs its own key, not this one.", None);
    }
    if matches!(id, Openai | Deepseek | Trustedrouter) && key.starts_with("sk-or-") {
        return wrong(
            "This looks like an OpenRouter key. Choose OpenRouter for it.",
            Some(Openrouter),
        );
    }
    if matches!(id, Deepseek | Trustedrouter) && key.starts_with("sk-proj-") {
        return wrong(
            "This looks like an OpenAI key. Choose OpenAI for it.",
            Some(Openai),
        );
    }
    if id == Openrouter && !key.starts_with("sk-or-") {
        return wrong(
            "OpenRouter keys start with sk-or-. This one does not.",
            None,
        );
    }
    if id == Gemini && key.starts_with("sk-") {
        return wrong(
            "This is not a Gemini key. Create one in Google AI Studio.",
            None,
        );
    }
    if matches!(id, Openai | Deepseek | Trustedrouter)
        && (key.starts_with("AIza") || key.starts_with("AQ."))
    {
        return wrong(
            "This looks like a Google key. Choose Google for it.",
            Some(Gemini),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_keys_for_the_wrong_provider() {
        let w = check_key(ProviderId::Openai, "sk-or-abc").unwrap();
        assert_eq!(w.suggested, Some(ProviderId::Openrouter));
        assert!(check_key(ProviderId::Openrouter, "sk-abc").is_some());
        assert!(check_key(ProviderId::Gemini, "sk-abc").is_some());
        assert_eq!(
            check_key(ProviderId::Deepseek, "AIzaX").unwrap().suggested,
            Some(ProviderId::Gemini)
        );
        assert!(check_key(ProviderId::Vercel, "sk-abc").is_some());
    }

    #[test]
    fn accepts_matching_keys() {
        assert!(check_key(ProviderId::Openai, "sk-proj-abc").is_none());
        assert!(check_key(ProviderId::Openrouter, "sk-or-v1-abc").is_none());
        assert!(check_key(ProviderId::Custom, "anything").is_none());
        assert!(check_key(ProviderId::Gemini, "AIzaXYZ").is_none());
    }
}
