//! Cheap tiers in front of the cloud model, and the checks between batched steps.
use crate::desktop::{Control, Desktop, WindowInfo};
use crate::safety::{Risk, classify_name};
use futures_util::StreamExt;
use glint_ai::{ChatEvent, ChatRequest, Message, Provider, Tool};
use serde_json::json;
use std::time::Duration;

/// How long a batched step waits for its control to show up.
const SETTLE: Duration = Duration::from_millis(100);
const SETTLE_TRIES: u32 = 15;

fn words(text: &str) -> String {
    let filler = ["the", "a", "an", "button", "link", "tab"];
    let lower = text.to_lowercase();
    let w: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !filler.contains(w))
        .collect();
    w.join(" ")
}

/// X of "open the X page", "show the X tab" or "buka halaman X".
fn place(goal: &str) -> Option<&str> {
    if let Some(x) = ["buka halaman ", "buka tab ", "buka menu ", "buka bagian "]
        .iter()
        .find_map(|p| goal.strip_prefix(p))
    {
        return Some(x);
    }
    let rest = ["open the ", "go to the ", "show the "]
        .iter()
        .find_map(|p| goal.strip_prefix(p))?;
    [" page", " section", " tab", " menu", " panel"]
        .iter()
        .find_map(|s| rest.strip_suffix(s))
}

/// Index of the only control a "click X" goal names exactly. None sends the goal to a model.
pub fn named_click(goal: &str, controls: &[Control]) -> Option<usize> {
    // As said first: "Buy now" is a name. Then without the chatter and verb typos.
    exact_click(goal, controls).or_else(|| exact_click(&crate::commands::spoken(goal), controls))
}

fn exact_click(goal: &str, controls: &[Control]) -> Option<usize> {
    let g = goal.trim().trim_end_matches(['.', '!']).to_lowercase();
    // "open the billing section" is a click on "Billing", unless that click is risky
    let place = place(&g);
    let want = match ["click on ", "click ", "klik ", "tekan tombol "]
        .iter()
        .find_map(|p| g.strip_prefix(p))
    {
        Some(rest) => rest,
        None => place.or_else(|| g.strip_prefix("press ").filter(|r| r.ends_with(" button")))?,
    };
    let want = words(want);
    if want.is_empty() {
        return None;
    }
    let safe = |c: &Control| classify_name(&c.name) == Risk::Other;
    let only = |fits: &dyn Fn(&Control) -> bool| {
        let hits: Vec<usize> = (0..controls.len())
            .filter(|&i| fits(&controls[i]))
            .collect();
        match hits[..] {
            [i] => Some(i),
            _ => None,
        }
    };
    if controls.iter().any(|c| words(&c.name) == want) {
        return only(&|c| words(&c.name) == want && (place.is_none() || safe(c)));
    }
    // One typo: a single control that close, and never a risky one.
    let i = only(&|c| glint_win::near(&want, &words(&c.name)))?;
    safe(&controls[i]).then_some(i)
}

/// Ask a local model for one click from the text list. None means: ask the cloud model.
pub async fn local_pick(
    local: &dyn Provider,
    goal: &str,
    list: &str,
    controls: &[Control],
) -> Option<usize> {
    // More than one step is the cloud model's job.
    if [" and ", " then ", ", "]
        .iter()
        .any(|w| goal.to_lowercase().contains(w))
    {
        return None;
    }
    let tools = vec![
        Tool {
            name: "click".into(),
            description: "Click one control. This must finish the whole goal.".into(),
            parameters: json!({ "type": "object", "properties": { "number": { "type": "integer" } }, "required": ["number"] }),
        },
        Tool {
            name: "escalate".into(),
            description: "Use when no single control clearly finishes the goal.".into(),
            parameters: json!({ "type": "object", "properties": {} }),
        },
    ];
    let system = "Pick the one control that finishes the goal. Call exactly one tool. If unsure, call escalate.";
    let req = ChatRequest {
        messages: vec![
            Message::system(system),
            Message::user(format!("Goal: {goal}\n{list}")),
        ],
        tools,
        schema: None,
    };
    let mut stream = local.chat(req).await.ok()?;
    let mut calls = Vec::new();
    while let Some(ev) = stream.next().await {
        match ev {
            ChatEvent::ToolCall(c) => calls.push(c),
            ChatEvent::Error(_) => return None,
            ChatEvent::Done => break,
            _ => {}
        }
    }
    let [call] = calls.as_slice() else {
        return None;
    };
    let n = call
        .arguments
        .get("number")?
        .as_u64()
        .filter(|_| call.name == "click")?;
    let i = usize::try_from(n).ok()?.checked_sub(1)?;
    let name = words(&controls.get(i)?.name);
    let unique = !name.is_empty()
        && !crate::agent::off_goal(goal, &controls[i].name)
        && controls.iter().filter(|c| words(&c.name) == name).count() == 1;
    unique.then_some(i)
}

/// Fresh controls that hold `name`, waiting a little for the screen to catch up.
pub async fn wait_for(d: &dyn Desktop, name: &str) -> Option<Vec<Control>> {
    let name = name.to_lowercase();
    for _ in 0..SETTLE_TRIES {
        let controls = d.controls().unwrap_or_default();
        if controls
            .iter()
            .any(|c| c.name.to_lowercase().contains(&name))
        {
            return Some(controls);
        }
        tokio::time::sleep(SETTLE).await;
    }
    None
}

/// What a click can change: the front window and its controls.
pub type Screen = (Option<WindowInfo>, Vec<Control>);

pub fn screen(d: &dyn Desktop) -> Screen {
    (d.foreground().ok(), d.controls().unwrap_or_default())
}

const POLL: Duration = Duration::from_millis(100);

/// Poll until the screen differs from `before`, then until it holds still. False when nothing
/// changed in `max_ms`.
pub async fn wait_change(d: &dyn Desktop, before: &Screen, max_ms: u64) -> bool {
    let mut last: Option<Screen> = None;
    for _ in 0..max_ms / 100 {
        tokio::time::sleep(POLL).await;
        let now = screen(d);
        if let Some(l) = &last {
            if *l == now {
                return true;
            }
            last = Some(now);
        } else if now != *before {
            last = Some(now);
        }
    }
    last.is_some()
}

/// Index in `fresh` of the control that was at `i` in `seen`. Same name, role and order among
/// its namesakes, so the second "More" stays the second "More".
pub fn twin(seen: &[Control], fresh: &[Control], i: usize) -> Option<usize> {
    let c = seen.get(i)?;
    let same = |o: &&Control| o.name == c.name && o.role == c.role;
    let nth = seen[..i].iter().filter(same).count();
    fresh
        .iter()
        .enumerate()
        .filter(|(_, o)| same(o))
        .nth(nth)
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Rect;

    fn c(name: &str) -> Control {
        Control {
            id: name.into(),
            name: name.into(),
            role: "Button".into(),
            rect: Rect::default(),
            selected: None,
        }
    }

    #[test]
    fn only_a_unique_exact_name_matches() {
        let list = [c("Search"), c("Search settings"), c("Save"), c("Save")];
        assert_eq!(named_click("Click Search", &list), Some(0));
        assert_eq!(named_click("klik Search", &list), Some(0));
        assert_eq!(named_click("press the search button.", &list), Some(0));
        assert_eq!(named_click("click Save", &list), None);
        assert_eq!(named_click("click Sear", &list), None);
        assert_eq!(named_click("press enter", &list), None);
        assert_eq!(named_click("search for cats", &list), None);
        let list = [c("Billing"), c("Delete")];
        assert_eq!(named_click("open the billing section", &list), Some(0));
        assert_eq!(named_click("buka halaman billing", &list), Some(0));
        assert_eq!(named_click("open the delete page", &list), None);
        let list = [c("Search"), c("Delete")];
        assert_eq!(named_click("ok now clik serch please", &list), Some(0));
        assert_eq!(named_click("click delet", &list), None);
        let list = [c("Search"), c("Searsh")];
        assert_eq!(named_click("click searh", &list), None);
    }
}
