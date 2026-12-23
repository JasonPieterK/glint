//! The loop for a small local model: a few ranked controls, one constrained JSON answer per step.
//! Clicks run without a question, typing and Enter always ask, risky controls are never offered.
use crate::agent::{Agent, MOVED, Outcome, Status, Tokens, count, expects_change, front_app};
use crate::commands::{Command, DEFAULT_SCROLL, Target};
use crate::desktop::{Control, Desktop, Dir};
use crate::i18n::t;
use crate::router;
use crate::safety::{Risk, UiHooks, classify_in, classify_name};
use futures_util::StreamExt;
use glint_ai::{ChatEvent, ChatRequest, Message, Provider, estimate_tokens};
use serde_json::{Value, json};

const STEPS: usize = 8;
const TRIES: usize = 2;
const SHOWN: usize = 10;

const SYSTEM: &str = "Operate a Windows program one step at a time. Reply with one JSON object. \
action: \"click\" (\"number\" of a listed control), \"type\" (\"text\" into the focused field), \
\"enter\", \"scroll\" (show more), \"done\" (goal reached), \"stuck\" (nothing listed helps). \
Do not guess. /no_think";

/// Words the small model may not click, on top of every risk `classify_name` knows.
const NEVER: &[&str] = &[
    "close",
    "quit",
    "exit",
    "delete",
    "remove",
    "uninstall",
    "install",
    "format",
    "reset",
    "restart",
    "shut down",
    "sign out",
    "log out",
    "log off",
    "unsubscribe",
    "accept",
    "agree",
    "allow",
    "send",
    "pay",
    "payment",
    "buy",
    "order",
    "kill",
];
const NEVER_ANYWHERE: &[&str] = &[
    "关闭", "關閉", "닫기", "退出", "종료", "tutup", "keluar", "hapus", "kirim", "bayar", "beli",
];

pub(crate) fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn never(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    let spaced = format!(" {} ", words(&lower).join(" "));
    classify_name(&lower) != Risk::Other
        || matches!(lower.as_str(), "x" | "×" | "✕")
        || NEVER.iter().any(|w| spaced.contains(&format!(" {w} ")))
        || NEVER_ANYWHERE.iter().any(|w| lower.contains(w))
}

/// Indonesian words for what English programs call a control.
const ALSO: &[(&str, &str)] = &[
    ("simpan", "save"),
    ("cetak", "print"),
    ("cari", "search"),
    ("bahasa", "language"),
    ("unduh", "download"),
    ("unduhan", "downloads"),
    ("bagikan", "share"),
    ("pilih", "select"),
    ("tema", "theme"),
    ("gelap", "dark"),
    ("baru", "new"),
    ("kembali", "back"),
    ("pengaturan", "settings"),
    ("tampilan", "view"),
];

/// Indexes of the controls to offer, the ones that share words with the goal first.
fn ranked(goal: &str, controls: &[Control], failed: &[(String, String)]) -> Vec<usize> {
    const FILLER: &[&str] = &[
        "the", "to", "in", "on", "of", "an", "and", "this", "my", "me", "for", "with", "it",
    ];
    let lower = goal.to_lowercase();
    let mut want: Vec<String> = words(goal)
        .into_iter()
        .filter(|w| w.len() > 1 && !FILLER.contains(&w.as_str()))
        .collect();
    let also: Vec<String> = ALSO
        .iter()
        .filter(|(id, _)| want.iter().any(|w| w == id))
        .map(|(_, en)| en.to_string())
        .collect();
    want.extend(also);
    let score = |c: &Control| {
        let have = words(&c.name);
        let shared = want
            .iter()
            .filter(|w| {
                have.iter().any(|h| {
                    h == *w
                        || (w.len() > 3
                            && h.len() > 3
                            && (h.starts_with(*w) || w.starts_with(h.as_str())))
                })
            })
            .count();
        // languages without spaces
        let whole = !c.name.is_ascii() && lower.contains(&c.name.to_lowercase());
        shared + usize::from(whole)
    };
    let mut list: Vec<usize> = (0..controls.len())
        .filter(|&i| {
            let c = &controls[i];
            !c.name.trim().is_empty()
                && c.rect.width() > 0
                && c.rect.height() > 0
                && !never(&c.name)
                && !failed.iter().any(|(n, r)| *n == c.name && *r == c.role)
        })
        .collect();
    list.sort_by_key(|&i| std::cmp::Reverse(score(&controls[i])));
    list.truncate(SHOWN);
    list
}

/// The JSON object in a reply, without what a thinking model puts before it.
fn answer(text: &str) -> Option<Value> {
    let text = text.rsplit("</think>").next()?;
    let (from, to) = (text.find('{')?, text.rfind('}')?);
    serde_json::from_str(text.get(from..=to)?).ok()
}

impl Agent {
    pub(crate) async fn small_loop(
        &self,
        goal: &str,
        provider: &dyn Provider,
        d: &dyn Desktop,
        hooks: &dyn UiHooks,
        tokens: &mut Tokens,
        tiers: &mut Vec<&'static str>,
    ) -> Outcome {
        let lang = self.cfg.language.as_str();
        let declined = t(lang, "error.declined");
        let mut steps: Vec<String> = Vec::new();
        let mut history: Vec<String> = Vec::new();
        let mut failed: Vec<(String, String)> = Vec::new();
        let mut screens: Vec<router::Screen> = Vec::new();
        let mut tries = 0;

        for _ in 0..STEPS.min(self.cfg.max_steps) {
            if hooks.stop().is_set() {
                return self.out(Status::Stopped, "pill.stopped", steps);
            }
            if tries >= TRIES {
                return self.out(Status::Stopped, "error.need_cloud", steps);
            }
            hooks.status(t(lang, "pill.looking"));
            let app = front_app(d);
            let controls = d.controls().unwrap_or_default();
            let shown = ranked(goal, &controls, &failed);
            let front = d.foreground().unwrap_or_default();
            // Not offered where the text could run a command, nor where Enter would send or run.
            let harmless = |c: &Command| classify_in(c, None, &front) == Risk::Other;
            let mut actions = vec!["done", "stuck"];
            if !shown.is_empty() {
                actions.push("click");
            }
            if harmless(&Command::Type("a".into())) {
                actions.push("type");
            }
            if harmless(&Command::Press("enter".into())) {
                actions.push("enter");
            }
            actions.push("scroll");
            let mut user = format!("Goal: {goal}");
            if !self.cfg.instructions.trim().is_empty() {
                user.push_str(&format!(
                    "\nUser instructions: {}",
                    self.cfg.instructions.trim()
                ));
            }
            if !history.is_empty() {
                user.push_str(&format!("\nDone so far: {}", history.join(", ")));
            }
            user.push_str("\nControls:");
            for (n, &i) in shown.iter().enumerate() {
                let name: String = controls[i].name.chars().take(40).collect();
                user.push_str(&format!("\n{}. {name}", n + 1));
                if !controls[i].role.eq_ignore_ascii_case("button") {
                    user.push_str(&format!(" [{}]", controls[i].role));
                }
            }
            let req = ChatRequest {
                messages: vec![Message::system(SYSTEM), Message::user(user)],
                tools: Vec::new(),
                schema: Some(json!({
                    "type": "object",
                    "properties": {
                        "action": { "type": "string", "enum": actions },
                        "number": { "type": "integer", "minimum": 0, "maximum": shown.len() },
                        "text": { "type": "string", "maxLength": 200 }
                    },
                    "required": ["action", "number"]
                })),
            };

            hooks.status(t(lang, "pill.thinking"));
            let estimate = estimate_tokens(&req);
            let mut stream = match provider.chat(req).await {
                Ok(s) => s,
                Err(e) => return crate::agent::fail(e.to_string(), steps),
            };
            let (mut text, mut usage) = (String::new(), None);
            while let Some(ev) = stream.next().await {
                match ev {
                    ChatEvent::TextDelta(s) => text.push_str(&s),
                    ChatEvent::Usage { input, output } => usage = Some((input, output)),
                    ChatEvent::Error(e) => return crate::agent::fail(e, steps),
                    ChatEvent::Done => break,
                    ChatEvent::ToolCall(_) => {}
                }
                if hooks.stop().is_set() {
                    return self.out(Status::Stopped, "pill.stopped", steps);
                }
            }
            count(tokens, usage, estimate, &text, &[]);

            let reply = answer(&text).unwrap_or_default();
            let action = reply["action"].as_str().unwrap_or("");
            if action == "done" && !history.is_empty() {
                return Outcome {
                    status: Status::Done,
                    text: t(lang, "pill.done").to_string(),
                    steps,
                    tokens: Tokens::default(),
                    tiers: Vec::new(),
                };
            }
            // "done" before anything happened is a guess
            if action == "stuck" || action == "done" {
                return self.out(Status::Stopped, "error.need_cloud", steps);
            }
            if front_app(d) != app {
                tries += 1;
                history.push(MOVED.into());
                continue;
            }
            if !actions.contains(&action) {
                tries += 1;
                continue;
            }
            tiers.push("local-model");
            if action != "click" {
                let cmd = match (action, reply["text"].as_str()) {
                    ("enter", _) => Command::Press("enter".into()),
                    // shortcut: down only, add "up" if a goal needs it
                    ("scroll", _) => Command::Scroll {
                        dir: Dir::Down,
                        amount: DEFAULT_SCROLL,
                    },
                    // a line break would submit, and a small model gets no secrets
                    (_, Some(s))
                        if !s.is_empty() && !s.contains(['\n', '\r']) && !s.contains("{{") =>
                    {
                        Command::Type(s.into())
                    }
                    _ => {
                        tries += 1;
                        continue;
                    }
                };
                let line = cmd.to_line().unwrap_or_default();
                hooks.status(&line);
                let before = router::screen(d);
                match self
                    .act(
                        cmd,
                        d,
                        hooks,
                        &controls,
                        &mut steps,
                        true,
                        action != "scroll",
                    )
                    .await
                {
                    None => return self.out(Status::Stopped, "pill.stopped", steps),
                    Some(Err(e)) if e == declined => return crate::agent::fail(e, steps),
                    Some(Err(_)) => tries += 1,
                    Some(Ok(_)) => {
                        router::wait_change(d, &before, 1000).await;
                        history.push(line);
                    }
                }
                continue;
            }

            let Some(&i) = reply["number"]
                .as_u64()
                .and_then(|n| (n as usize).checked_sub(1))
                .and_then(|n| shown.get(n))
            else {
                tries += 1;
                continue;
            };
            // the model took a while: list again for fresh ids and rectangles
            let before = router::screen(d);
            let Some(now) = router::twin(&controls, &before.1, i) else {
                tries += 1;
                continue;
            };
            let target = Target::Number(now as u32 + 1);
            let (name, role) = (controls[i].name.clone(), controls[i].role.clone());
            let line = format!("click {name}");
            hooks.status(&line);
            let cmd = Command::Click(target.clone());
            match self
                .act(cmd, d, hooks, &before.1, &mut steps, true, false)
                .await
            {
                None => return self.out(Status::Stopped, "pill.stopped", steps),
                Some(Err(e)) if e == declined => return crate::agent::fail(e, steps),
                Some(Err(_)) => {
                    tries += 1;
                    failed.push((name, role));
                }
                Some(Ok(_)) => {
                    // by name, so a saved workflow can replay it
                    steps.pop();
                    if expects_change(&target, d, &before.1)
                        && !router::wait_change(d, &before, 1500).await
                    {
                        tries += 1;
                        failed.push((name, role));
                        continue;
                    }
                    steps.push(line.clone());
                    history.push(line);
                    // back on a screen it has seen: the same control again would undo it
                    if screens.contains(&router::screen(d)) {
                        failed.push((name, role));
                    }
                    screens.push(before);
                }
            }
        }
        self.out(Status::StepLimit, "error.step_limit", steps)
    }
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
            rect: Rect {
                left: 0,
                top: 0,
                right: 10,
                bottom: 10,
            },
            selected: None,
        }
    }

    #[test]
    fn never_offers_risky_controls_and_ranks_by_the_goal() {
        let mut list: Vec<Control> = [
            "Close",
            "Delete all",
            "Send",
            "Pay now",
            "Payment",
            "Uninstall",
            "Sign out",
            "×",
            "닫기",
            "Information",
        ]
        .iter()
        .map(|n| c(n))
        .collect();
        list.extend((0..12).map(|i| c(&format!("Row {i}"))));
        list.push(c("Network settings"));
        let got = ranked("open the network settings", &list, &[]);
        assert_eq!(got.len(), SHOWN);
        assert_eq!(list[got[0]].name, "Network settings");
        assert_eq!(list[got[1]].name, "Information");
        let failed = [("Network settings".to_string(), "Button".to_string())];
        assert_eq!(
            list[ranked("network", &list, &failed)[0]].name,
            "Information"
        );
    }

    #[test]
    fn reads_json_after_thinking() {
        let got = answer("<think>\n{no}\n</think>\n{\"action\":\"done\",\"number\":0}").unwrap();
        assert_eq!(got["action"], "done");
        assert!(answer("<think>{cut").is_none());
        assert!(answer("no").is_none());
    }
}
