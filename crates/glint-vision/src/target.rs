//! Match a spoken target ("save button") to a control by normalized name.
use glint_win::uia::Node;

const FILLER: [&str; 9] = [
    "the", "a", "an", "button", "icon", "link", "tab", "please", "on",
];

/// Lowercase, keep letters and digits, split on everything else.
pub fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn core(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .collect()
}

/// Best control for a spoken target, or None. An exact name beats a name that
/// starts with the target, which beats a name that contains it. Ties go to the
/// shorter name. Disabled and non-control nodes are ignored.
pub fn find<'a>(nodes: &'a [Node], spoken: &str) -> Option<&'a Node> {
    let want = core(spoken);
    if want.is_empty() {
        return None;
    }
    nodes
        .iter()
        .filter(|n| n.is_control && n.enabled)
        .filter_map(|n| {
            let have = core(&n.name);
            let score = if have == want {
                3
            } else if have.starts_with(&want) {
                2
            } else if have.windows(want.len()).any(|w| w == want.as_slice()) {
                1
            } else {
                return None;
            };
            Some((score, std::cmp::Reverse(have.len()), n))
        })
        .max_by_key(|(s, len, _)| (*s, *len))
        .map(|(_, _, n)| n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_win::Rect;

    fn node(id: usize, name: &str) -> Node {
        Node {
            id,
            name: name.into(),
            role: "Button",
            rect: Rect::default(),
            enabled: true,
            can_invoke: true,
            is_control: true,
            selected: None,
        }
    }

    #[test]
    fn normalizes() {
        assert_eq!(words("Save As..."), vec!["save", "as"]);
        assert_eq!(core("the Save button"), vec!["save"]);
    }

    #[test]
    fn prefers_exact_then_shorter() {
        let n = [
            node(0, "Save As"),
            node(1, "Save"),
            node(2, "Autosave settings"),
        ];
        assert_eq!(find(&n, "save button").unwrap().id, 1);
        assert_eq!(find(&n, "save as").unwrap().id, 0);
        assert!(find(&n, "delete").is_none());
        assert!(find(&n, "the button").is_none());
    }
}
