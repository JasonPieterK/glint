//! The loop for a small local model: a few ranked controls, one constrained JSON answer per step.
//! Clicks run without a question, typing and Enter always ask, risky controls are never offered.
use crate::agent::{
    Agent, MOVED, Outcome, Status, Tokens, count, front_app, left_app, off_goal, unless_told,
};
use crate::commands::{Command, DEFAULT_SCROLL, Target};
use crate::desktop::{Control, Desktop, Dir, Rect};
use crate::i18n::t;
use crate::op;
use crate::router;
use crate::safety::{Risk, Told, UiHooks, classify_in, classify_name};
use futures_util::StreamExt;
use glint_ai::{ChatEvent, ChatRequest, Message, Provider, estimate_tokens};
use serde_json::{Value, json};

const STEPS: usize = 8;
const TRIES: usize = 2;
const SHOWN: usize = 10;
const NOTHING: &str = "nothing visible changed";

const SYSTEM: &str = "Operate a Windows program one step at a time. Reply with one JSON object. \
action: \"click\" (\"number\" of a listed control), \"type\" (\"text\" into the focused field), \
\"enter\", \"scroll\" (show more), \"done\" (goal reached), \"stuck\" (nothing listed helps). \
The goal may have typos or Indonesian words: take the control that means the same. \
If two controls fit equally well, or none does, reply stuck. Do not guess. /no_think";

/// Buttons that refuse. Offered only when the goal says the word.
const REFUSE: &[&str] = &[
    "cancel", "decline", "reject", "deny", "leave", "batal", "tolak",
];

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
    ("tambah", "add"),
    ("lanjut", "next"),
    ("batal", "cancel"),
    ("bantuan", "help"),
    ("suara", "sound"),
    ("jaringan", "network"),
];

/// Words of the goal a control name may share, Indonesian ones also in English.
pub(crate) fn wanted(goal: &str) -> Vec<String> {
    const FILLER: &[&str] = &[
        "the", "to", "in", "on", "of", "an", "and", "this", "my", "me", "for", "with", "it",
    ];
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
    want
}

/// How many wanted words a name holds. A longer form counts: "Adapters" holds "adapter".
pub(crate) fn shared(goal: &str, want: &[String], name: &str) -> usize {
    let have = words(name);
    let shared = want
        .iter()
        .filter(|w| {
            have.iter().any(|h| {
                h == *w
                    || (w.len() > 3
                        && h.len() > 3
                        && (h.starts_with(*w) || w.starts_with(h.as_str())))
                    || glint_win::near(w, h)
            })
        })
        .count();
    // languages without spaces
    let whole = !name.is_ascii() && goal.to_lowercase().contains(&name.to_lowercase());
    shared + usize::from(whole)
}

/// Indexes of the controls to offer, the ones that share words with the goal first.
fn ranked(goal: &str, controls: &[Control], failed: &[(String, String)]) -> Vec<usize> {
    let want = wanted(goal);
    let said = format!(" {} ", words(goal).join(" "));
    let text = says(goal, TEXT);
    // shared words first, then a name the goal says in full, then a field for text
    let score = |c: &Control| {
        let name = words(&c.name).join(" ");
        (
            shared(goal, &want, &c.name),
            said.contains(&format!(" {name} ")),
            text && op::takes_text(&c.role),
        )
    };
    let mut list: Vec<usize> = (0..controls.len())
        .filter(|&i| {
            let c = &controls[i];
            !c.name.trim().is_empty()
                && c.rect.width() > 0
                && c.rect.height() > 0
                && !never(&c.name)
                && !off_goal(goal, &c.name)
                && !words(&c.name)
                    .iter()
                    .any(|w| REFUSE.contains(&w.as_str()) && !want.contains(w))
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

/// Words that say what to do, not which control.
const DOING: &[&str] = &[
    "open", "click", "press", "go", "turn", "show", "set", "select", "change", "make", "use",
    "switch", "check", "please", "buka", "klik", "tekan", "nyalakan", "matikan",
];

/// Goal words that name a thing.
fn things(goal: &str) -> Vec<String> {
    wanted(goal)
        .into_iter()
        .filter(|w| w.len() > 2 && !DOING.contains(&w.as_str()))
        .collect()
}

/// The check behind "done": a listed control that holds a goal word which no clicked name,
/// window title or selected control holds yet means the goal is not reached.
fn open_word(goal: &str, clicked: &[String], d: &dyn Desktop, shown: &[Control]) -> Option<String> {
    let mut covered = clicked.join(" ");
    covered.push_str(&format!(
        " {}",
        d.foreground().map(|w| w.title).unwrap_or_default()
    ));
    for c in shown.iter().filter(|c| c.selected == Some(true)) {
        covered.push_str(&format!(" {}", c.name));
    }
    let left: Vec<String> = things(goal)
        .into_iter()
        .filter(|w| shared(w, std::slice::from_ref(w), &covered) == 0)
        .collect();
    left.into_iter().find(|w| {
        shown
            .iter()
            .any(|c| shared(w, std::slice::from_ref(w), &c.name) > 0)
    })
}

/// Goals that need text in a field: a click or a scroll alone never ends them.
const TEXT: &[&str] = &[
    "search", "find", "type", "write", "enter", "fill", "look up", "cari", "ketik", "tulis", "isi",
];

/// Goals where Enter follows the text.
const SEEK: &[&str] = &["search", "find", "look up", "cari"];

/// Words that join two steps.
const AND: &[&str] = &["and", "then", "dan", "lalu", "kemudian"];

/// A new instruction comes on its own line, so it is a second step.
fn one_step(goal: &str) -> bool {
    !words(goal).iter().any(|w| AND.contains(&w.as_str())) && !goal.contains([',', '\n'])
}

/// The switch is already as the goal wants it, so a click would turn it the wrong way.
fn already(goal: &str, c: &Control) -> bool {
    let said = words(goal);
    let has = |any: &[&str]| said.iter().any(|w| any.contains(&w.as_str()));
    let turn = has(&["turn", "switch"]);
    let on = turn && has(&["on"]) || has(&["enable", "nyalakan", "aktifkan"]);
    let off = turn && has(&["off"]) || has(&["disable", "matikan", "nonaktifkan"]);
    on != off
        && matches!(c.role.as_str(), "CheckBox" | "Button")
        && c.selected == Some(on)
        && shared(goal, &things(goal), &c.name) > 0
}

/// The last step ended the goal, so the model need not say so. Small models repeat a click that
/// worked. The screen still has the same controls, and each goal word on it is covered.
fn finished(
    goal: &str,
    clicked: &[String],
    typed: bool,
    field: bool,
    before: &router::Screen,
    d: &dyn Desktop,
) -> bool {
    let now = d.controls().unwrap_or_default();
    // the goal is one step and says the whole name: "mute the call" and "Mute"
    let said = words(goal);
    let last = clicked.last().map_or("", String::as_str);
    let name = words(last);
    let named = one_step(goal) && !name.is_empty() && name.iter().all(|w| said.contains(w));
    // "change the title to Report" is not done when the field "Title" has the focus
    let only = things(goal).iter().all(|w| {
        matches!(w.as_str(), "field" | "box" | "bar" | "kolom" | "kotak")
            || shared(w, std::slice::from_ref(w), last) > 0
    });
    (typed || !needs_text(goal, last) && (!field || named && only))
        && same_names(&before.1, &now)
        && (named || open_word(goal, clicked, d, &now).is_none())
}

fn says(goal: &str, any: &[&str]) -> bool {
    let said = format!(" {} ", words(goal).join(" "));
    any.iter().any(|w| said.contains(&format!(" {w} "))) && !said.contains(" find out ")
}

/// The text of a search goal: "search this page for old invoices" gives "old invoices".
fn query(goal: &str) -> Option<String> {
    // new words can correct the text, so the model gives it
    if goal.contains('\n') {
        return None;
    }
    let lower = goal.to_lowercase();
    // `lower` can have other byte offsets than `goal` in some languages
    let goal = if lower.len() == goal.len() {
        goal
    } else {
        &lower
    };
    // the spaces keep "research" out
    let verb = SEEK
        .iter()
        .filter_map(|w| {
            let at = format!(" {lower}").find(&format!(" {w} "))?;
            Some((at, w.len()))
        })
        .min()?;
    let mut from = verb.0 + verb.1;
    if let Some(i) = lower.get(from..)?.find(" for ") {
        from += i + 5;
    }
    let rest = lower.get(from..)?;
    let to = [" on th", " in th", " in here", " di sini", " di halaman"]
        .iter()
        .filter_map(|w| rest.find(w))
        .min()
        .unwrap_or(rest.len());
    let text = goal
        .get(from..from + to)?
        .trim()
        .trim_matches(['"', '.', '?']);
    (!text.is_empty()).then(|| text.to_string())
}

/// The goal wants text in a field. "find the language button" does not: that names `clicked`.
fn needs_text(goal: &str, clicked: &str) -> bool {
    let named = |q: String| shared(&q, &things(&q), clicked) > 0;
    says(goal, TEXT) && !query(goal).is_some_and(named)
}

fn same_names(a: &[Control], b: &[Control]) -> bool {
    a.iter().map(|c| &c.name).eq(b.iter().map(|c| &c.name))
}

/// Two controls the goal cannot tell apart: they hold the same goal words.
fn equals(goal: &str, shown: &[Control]) -> Option<Vec<Control>> {
    let want = things(goal);
    let said = format!(" {} ", words(goal).join(" "));
    let key = |c: &Control| {
        let name = words(&c.name).join(" ");
        let held: Vec<bool> = want
            .iter()
            .map(|w| shared(w, std::slice::from_ref(w), &c.name) > 0)
            .collect();
        (held, said.contains(&format!(" {name} ")))
    };
    let first = key(shown.first()?);
    if !first.0.contains(&true) {
        return None;
    }
    let same: Vec<Control> = shown.iter().filter(|c| key(c) == first).cloned().collect();
    (same.len() > 1).then_some(same)
}

/// One numbered line of the list: name, role and state. Namesakes also get their place.
fn line(c: &Control, all: &[Control], window: Rect) -> String {
    let mut s: String = c.name.chars().take(40).collect();
    if !c.role.eq_ignore_ascii_case("button") {
        s.push_str(&format!(" [{}]", c.role));
    }
    match c.selected {
        Some(true) => s.push_str(" (on)"),
        Some(false) if matches!(c.role.as_str(), "CheckBox" | "Button") => s.push_str(" (off)"),
        _ => {}
    }
    if all.iter().filter(|o| o.name == c.name).count() > 1 {
        s.push_str(&format!(" ({})", op::place_of(c.rect, window)));
    }
    s
}

impl Agent {
    /// One decision per turn: list, ask, act, check, and tell the model what happened.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn small_loop(
        &self,
        goal: &str,
        // what the built-in steps did before
        before: &str,
        provider: &dyn Provider,
        d: &dyn Desktop,
        hooks: &dyn UiHooks,
        tokens: &mut Tokens,
        tiers: &mut Vec<&'static str>,
    ) -> Outcome {
        let lang = self.cfg.language.as_str();
        let declined = t(lang, "error.declined");
        let mut goal = goal.to_string();
        let mut run = op::Run::new(d, hooks);
        (run.local, run.ask_all) = (true, true);
        // what worked, what the last step did, and what not to try again
        let mut history: Vec<String> = Vec::new();
        let mut clicked: Vec<String> = Vec::new();
        let mut last = String::new();
        let mut problem: Option<String> = None;
        let mut failed: Vec<(String, String)> = Vec::new();
        let mut screens: Vec<router::Screen> = Vec::new();
        let mut moves: Vec<(router::Screen, String)> = Vec::new();
        let (mut tries, mut asked, mut refused) = (0, false, 0);
        let mut typed = false;
        // the last click left the screen as it was, so it was a field
        let mut in_field = false;
        // the lists that a scroll has already moved past
        let mut scrolled: Vec<router::Screen> = Vec::new();
        let done = |steps: Vec<String>| Outcome {
            status: Status::Done,
            text: t(lang, "pill.done").to_string(),
            steps,
            tokens: Tokens::default(),
            tiers: Vec::new(),
        };

        let told = || hooks.told().is_some_and(Told::waiting);
        for _ in 0..STEPS.min(self.cfg.max_steps) {
            if hooks.stop().is_set() || !self.wait_for_box(d, hooks).await {
                return self.out(Status::Stopped, "pill.stopped", run.steps);
            }
            for line in hooks.told().map(Told::take).unwrap_or_default() {
                goal.push_str(&format!("\n{line}"));
                (typed, in_field, tries) = (false, false, 0);
                moves.clear();
                // a field can take the new text, and a second click elsewhere would undo the first
                failed.retain(|(_, role)| !op::takes_text(role));
            }
            let goal = goal.as_str();
            if tries >= TRIES {
                let mut out = self.out(Status::Stopped, "error.need_cloud", run.steps);
                if let Some(why) = problem {
                    out.text = why;
                }
                return out;
            }
            if left_app(&run.lock, d) {
                return self.out(Status::Stopped, "error.left_app", run.steps);
            }
            hooks.status(t(lang, "pill.looking"));
            let app = front_app(d);
            let mut controls = d.controls().unwrap_or_default();
            controls.retain(|c| d.enabled(&c.id));
            let order = ranked(goal, &controls, &failed);
            let named = things(goal).join(" ");
            let mut shown: Vec<Control> = order.iter().map(|&i| controls[i].clone()).collect();
            let unmatched = !shown
                .iter()
                .any(|c| shared(goal, &things(goal), &c.name) > 0);
            if unmatched && !named.is_empty() {
                // text that is on screen but has no control
                let mut read = op::ocr_controls(d, &named);
                read.retain(|c| !never(&c.name) && !failed.iter().any(|f| f.0 == c.name));
                read.append(&mut shown);
                read.truncate(SHOWN);
                shown = read;
            }

            // two equally likely: ask once, do not guess
            if !asked
                && history.is_empty()
                && let Some(same) = equals(goal, &shown)
            {
                if !self.wait_for_box(d, hooks).await || told() {
                    continue;
                }
                asked = true;
                let Some(pick) = op::choose(d, hooks, &same).await else {
                    let mut out = self.out(Status::Stopped, "error.need_cloud", run.steps);
                    let names: Vec<&str> = same.iter().map(|c| c.name.as_str()).collect();
                    out.text =
                        format!("I need to know which one you mean: {}.", names.join(" or "));
                    return out;
                };
                shown = vec![pick];
            }

            let front = d.foreground().unwrap_or_default();
            let on = d.focused();
            // Not offered where the text could run a command, nor where Enter would send or run.
            let harmless = |c: &Command| classify_in(c, None, on.as_ref(), &front) == Risk::Other;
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
            // the goal needs text and a field was clicked: only its text can come next
            if in_field && !typed && actions.contains(&"type") {
                actions.retain(|a| matches!(*a, "type" | "stuck"));
            }
            // the text is in: send it, or press a button that the goal names
            if in_field && typed {
                actions.retain(|a| matches!(*a, "enter" | "done") || *a == "click" && !unmatched);
            }
            let mut user = format!("Goal: {goal}");
            if !before.is_empty() {
                user.push_str(&format!("\n{before}"));
            }
            if !self.cfg.instructions.trim().is_empty() {
                user.push_str(&format!(
                    "\nUser instructions: {}",
                    self.cfg.instructions.trim()
                ));
            }
            if !history.is_empty() {
                user.push_str(&format!("\nDone so far: {}", history.join(", ")));
            }
            if !last.is_empty() {
                user.push_str(&format!("\nLast result: {last}"));
            }
            let ask_text = !actions.contains(&"click") && in_field && !typed;
            if ask_text {
                shown.clear();
                user.push_str("\nThe field has the focus. Reply type with the text for it.");
            } else {
                user.push_str("\nControls:");
            }
            for (n, c) in shown.iter().enumerate() {
                user.push_str(&format!("\n{}. {}", n + 1, line(c, &shown, front.rect)));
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
            let (mut text, mut usage) = (String::new(), None);
            // the text of a search is in the goal, and Enter ends it: neither needs a model
            let send = in_field && typed && says(goal, SEEK) && actions.contains(&"enter");
            let own = match (ask_text, send) {
                (true, _) if !says(goal, AND) => query(goal)
                    .map(|q| json!({ "action": "type", "number": 0, "text": q }).to_string()),
                (_, true) => Some(json!({ "action": "enter", "number": 0 }).to_string()),
                _ => None,
            };
            let send = own.is_some();
            let mut stream = match send {
                true => {
                    text = own.unwrap_or_default();
                    futures_util::stream::empty().boxed()
                }
                false => match unless_told(hooks, provider.chat(req)).await {
                    Some(Ok(s)) => s,
                    Some(Err(e)) => return crate::agent::fail(e.to_string(), run.steps),
                    None => futures_util::stream::empty().boxed(),
                },
            };
            while let Some(ev) = unless_told(hooks, stream.next()).await.flatten() {
                match ev {
                    ChatEvent::TextDelta(s) => text.push_str(&s),
                    ChatEvent::Usage { input, output, .. } => usage = Some((input, output)),
                    ChatEvent::Error(e) => return crate::agent::fail(e, run.steps),
                    ChatEvent::Done => break,
                    ChatEvent::ToolCall(_) => {}
                }
                if hooks.stop().is_set() {
                    return self.out(Status::Stopped, "pill.stopped", run.steps);
                }
            }
            if !send {
                count(tokens, usage, estimate, &text, &[]);
            }
            if told() {
                continue;
            }

            let reply = answer(&text).unwrap_or_default();
            let action = reply["action"].as_str().unwrap_or("");
            // "done" before anything happened is a guess
            if action == "done" && !history.is_empty() {
                let Some(word) = open_word(goal, &clicked, d, &shown) else {
                    return done(run.steps);
                };
                refused += 1;
                last = format!("not done: nothing you did covers \"{word}\" yet.");
                if refused < 2 {
                    continue;
                }
                let mut out = self.out(Status::Stopped, "error.need_cloud", run.steps);
                out.text = format!("I could not confirm that the goal is done: \"{word}\".");
                return out;
            }
            // No listed name holds a word of the goal, so a click would be a guess and the control
            // can be further down. A scroll changes nothing else.
            let here = router::screen(d);
            if matches!(action, "click" | "stuck" | "done")
                && unmatched
                && !in_field
                && !shown.is_empty()
                && scrolled.len() < 3
                && !scrolled.contains(&here)
            {
                scrolled.push(here.clone());
                let down = Command::Scroll {
                    dir: Dir::Down,
                    amount: DEFAULT_SCROLL,
                };
                match self
                    .act(down, d, hooks, &controls, &mut run.steps, true, false)
                    .await
                {
                    None => return self.out(Status::Stopped, "pill.stopped", run.steps),
                    Some(Ok(_)) if router::wait_change(d, &here, 400).await => {
                        let new = d.controls().unwrap_or_default();
                        let fits = |c: &Control| shared(goal, &things(goal), &c.name) > 0;
                        if action != "click" || new.iter().any(fits) {
                            last = "scrolled down: the list changed".into();
                            continue;
                        }
                        // nothing better below: go back to the pick
                        run.steps.pop();
                        let _ = d.scroll(Dir::Up, DEFAULT_SCROLL);
                        router::wait_change(d, &(here.0.clone(), new), 400).await;
                    }
                    Some(Ok(_)) => {
                        run.steps.pop();
                    }
                    Some(Err(_)) => {}
                }
            }
            if action == "stuck" || action == "done" {
                let mut out = self.out(Status::Stopped, "error.need_cloud", run.steps);
                if let Some(why) = problem {
                    out.text = why;
                }
                return out;
            }
            if front_app(d) != app {
                tries += 1;
                last = MOVED.into();
                continue;
            }
            if !actions.contains(&action) {
                tries += 1;
                continue;
            }
            tiers.push("local-model");
            let screen = router::screen(d);
            let picked = reply["number"]
                .as_u64()
                .and_then(|n| (n as usize).checked_sub(1))
                .and_then(|n| shown.get(n));
            let cmd = match (action, reply["text"].as_str(), picked) {
                ("click", _, Some(c)) => Command::Click(Target::Name(c.name.clone())),
                ("enter", _, _) => Command::Press("enter".into()),
                // shortcut: down only, add "up" if a goal needs it
                ("scroll", _, _) => Command::Scroll {
                    dir: Dir::Down,
                    amount: DEFAULT_SCROLL,
                },
                // a line break would submit, and a small model gets no secrets
                ("type", Some(s), _)
                    if !s.is_empty() && !s.contains(['\n', '\r']) && !s.contains("{{") =>
                {
                    // a small model invents text: "find flights" gave "Jakarta"
                    let said = words(&format!("{goal} {}", self.cfg.instructions));
                    if !words(s).iter().all(|w| said.contains(w)) {
                        tries += 1;
                        last = format!("not typed: \"{s}\" is not in the goal.");
                        continue;
                    }
                    Command::Type(s.into())
                }
                _ => {
                    tries += 1;
                    continue;
                }
            };
            let said = cmd.to_line().unwrap_or_default();
            // the same step on the same screen would do the same again
            let step = (screen, format!("{said} {}", reply["number"]));
            if moves.contains(&step) {
                let mut out = self.out(Status::Stopped, "error.need_cloud", run.steps);
                out.text = problem.unwrap_or_else(|| {
                    format!("I stopped: \"{said}\" would repeat on the same screen.")
                });
                return out;
            }
            moves.push(step.clone());
            hooks.status(&said);

            if let Command::Click(_) = cmd {
                let Some(target) = picked.cloned() else {
                    continue;
                };
                let listed = match target.id == op::OCR_ID {
                    true => Vec::new(),
                    false => controls.clone(),
                };
                let key = (target.name.clone(), target.role.clone());
                if already(goal, &target) {
                    clicked.push(target.name.clone());
                    if open_word(goal, &clicked, d, &shown).is_none() {
                        return done(run.steps);
                    }
                    last = format!("\"{}\" is already right.", target.name);
                    history.push(last.clone());
                    failed.push(key);
                    continue;
                }
                match self.click_verified(&mut run, &listed, &target).await {
                    None => return self.out(Status::Stopped, "pill.stopped", run.steps),
                    Some(Err(e)) if e == declined => return crate::agent::fail(e, run.steps),
                    // the click did not go out: look again with the new words
                    Some(Err(_)) if told() => {}
                    Some(Err(e)) => {
                        // the pick was the best one, so any other control would be a guess
                        let lost = e == MOVED || e.ends_with(" is gone.");
                        if !lost {
                            let mut out = self.out(Status::Stopped, "error.need_cloud", run.steps);
                            out.text = e;
                            return out;
                        }
                        tries += 1;
                        failed.push(key);
                        last = e.clone();
                        problem = Some(e);
                    }
                    Some(Ok(what)) => {
                        history.push(said.clone());
                        clicked.push(target.name.clone());
                        let is_field = op::takes_text(&target.role);
                        last = format!("{said}: {what}");
                        problem = None;
                        if finished(goal, &clicked, typed, is_field, &step.0, d) {
                            return done(run.steps);
                        }
                        // a second click on a control that worked would undo it
                        let same = same_names(&step.0.1, &d.controls().unwrap_or_default());
                        let field = |f: crate::desktop::Found| op::takes_text(&f.role);
                        in_field = same
                            && (is_field
                                || needs_text(goal, &target.name) && d.focused().is_none_or(field));
                        if same {
                            failed.push(key.clone());
                        }
                        // back on a screen it has seen: the same control again would undo it
                        if screens.contains(&router::screen(d)) {
                            failed.push(key);
                        }
                        screens.push(step.0);
                    }
                }
                continue;
            }
            let result = match &cmd {
                Command::Type(s) => self.type_verified(&mut run, None, s).await,
                _ => {
                    let scroll = matches!(cmd, Command::Scroll { .. });
                    let act = self.act(
                        cmd.clone(),
                        d,
                        hooks,
                        &controls,
                        &mut run.steps,
                        true,
                        !scroll,
                    );
                    match act.await {
                        None => None,
                        Some(Err(e)) => Some(Err(e)),
                        Some(Ok(_)) => {
                            Some(Ok(match router::wait_change(d, &step.0, 1000).await {
                                true => "the screen changed".to_string(),
                                false => NOTHING.to_string(),
                            }))
                        }
                    }
                }
            };
            match result {
                None => return self.out(Status::Stopped, "pill.stopped", run.steps),
                Some(Err(e)) if e == declined => return crate::agent::fail(e, run.steps),
                Some(Err(e)) => {
                    tries += 1;
                    last = e;
                }
                Some(Ok(what)) => {
                    last = format!("{said}: {what}");
                    // a step that did nothing is not progress
                    if what != NOTHING {
                        history.push(said);
                        typed |= matches!(cmd, Command::Type(_));
                        if matches!(cmd, Command::Press(_)) {
                            // Enter after the text of a search ends a goal of one step
                            let sent = typed && says(goal, SEEK) && one_step(goal);
                            if sent || finished(goal, &clicked, typed, false, &step.0, d) {
                                return done(run.steps);
                            }
                            in_field = false;
                        }
                    }
                }
            }
        }
        self.out(Status::StepLimit, "error.step_limit", run.steps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn takes_the_search_text_from_the_goal() {
        for (goal, text) in [
            ("search this page for Old Invoices", "Old Invoices"),
            ("find cats on this page", "cats"),
            ("cari kucing lucu di sini", "kucing lucu"),
            ("find \"red shoes\"", "red shoes"),
        ] {
            assert_eq!(query(goal).as_deref(), Some(text), "{goal}");
        }
        assert!(needs_text("find cats on this page", "Search box"));
        assert!(!needs_text("find the language button", "Language"));
        assert_eq!(query("write my research on this page"), None);
        assert_eq!(query("search"), None);
        assert_eq!(query("open the menu"), None);
    }

    #[test]
    fn ranks_through_typos_and_full_names() {
        let list = [c("Save as"), c("Printer list"), c("Save"), c("Bluetooth")];
        assert_eq!(
            list[ranked("turn on blutooth", &list, &[])[0]].name,
            "Bluetooth"
        );
        assert_eq!(list[ranked("press save", &list, &[])[0]].name, "Save");
    }

    #[test]
    fn reads_json_after_thinking() {
        let got = answer("<think>\n{no}\n</think>\n{\"action\":\"done\",\"number\":0}").unwrap();
        assert_eq!(got["action"], "done");
        assert!(answer("<think>{cut").is_none());
        assert!(answer("no").is_none());
    }
}
