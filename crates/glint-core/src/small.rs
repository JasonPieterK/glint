//! The loop for a small local model: a few ranked controls, one constrained JSON answer per step.
//! Clicks run without a question, typing and Enter always ask, risky controls are never offered.
use crate::agent::{
    Agent, Lock, MOVED, Outcome, Status, Tokens, count, front_app, left_app, off_goal, unless_told,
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

const SYSTEM: &str = "Operate a Windows program one step at a time. Reply with one step: \
\"click N\" (N is the number of a listed control), \"type\" (put text into the focused field), \
\"enter\", \"scroll\" (show more), \"done\" (goal reached), \"stuck\" (nothing listed helps). \
The goal may have typos or Indonesian words: take the control that means the same. \
If two controls fit equally well, or none does, reply stuck. Do not guess. \
Examples: goal \"make the letters bigger\", listed Account, Accessibility: click Accessibility. \
Goal \"remove the noise\", listed Print, Copy: stuck. \
Goal \"send it later\", listed Home, More options: click More options. \
Goal \"show me red hats\", listed Cart, Search items [Edit]: click Search items. /no_think";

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
    ("layar", "screen"),
    ("layar", "display"),
    ("tegak", "portrait"),
    ("mendatar", "landscape"),
    ("ukuran", "size"),
    ("halaman", "page"),
    ("berkas", "file"),
    ("gambar", "picture"),
    ("warna", "color"),
    ("salin", "copy"),
    ("tempel", "paste"),
    ("urutkan", "sort"),
    ("tanggal", "date"),
    ("nama", "name"),
    ("akun", "account"),
    ("keamanan", "security"),
    ("sandi", "password"),
    ("masuk", "sign in"),
    ("perangkat", "devices"),
    ("nirkabel", "wireless"),
    ("ubah", "edit"),
    ("ganti", "change"),
    ("terang", "light"),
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

/// The reply without what a thinking model puts before it: "click 3", "done" or a JSON object.
fn answer(text: &str) -> Option<Value> {
    let text = text.rsplit("</think>").next()?;
    if let Ok(step) = serde_json::from_str::<String>(text.trim()) {
        return Some(match step.strip_prefix("click ") {
            Some(n) => json!({ "action": "click", "number": n.parse::<u32>().ok() }),
            None => json!({ "action": step }),
        });
    }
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
    "search", "find", "type", "write", "enter", "fill", "look up", "look for", "cari", "ketik",
    "tulis", "isi",
];

/// Goals where Enter follows the text.
const SEEK: &[&str] = &["search", "find", "look up", "look for", "cari"];

/// Goals that name a place in the document.
const GOTO: &[&str] = &["go to", "jump to"];

/// Fields that do nothing with their text before Enter.
const SENT: &[&str] = &["search", "find", "add", "cari", "tambah"];

/// Enter follows the text: a search, a jump to a place, or a field that says so.
fn submits(goal: &str, field: &str) -> bool {
    says(goal, SEEK) || says(goal, GOTO) || says(field, SENT)
}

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
    // the click chose this one of a list, and nothing else came up
    let chosen = one_step(goal)
        && now
            .iter()
            .any(|c| c.name == last && c.selected == Some(true));
    // "write it in two columns": there is no field to write in
    let no_field = chosen && !now.iter().any(|c| op::takes_text(&c.role));
    (typed || no_field || !needs_text(goal, last) && (!field || named && only))
        && same_names(&before.1, &now)
        && (named || chosen || open_word(goal, clicked, d, &now).is_none())
}

fn says(goal: &str, any: &[&str]) -> bool {
    let said = format!(" {} ", words(goal).join(" "));
    any.iter().any(|w| said.contains(&format!(" {w} "))) && !said.contains(" find out ")
}

/// What a search is for, said before its name.
const KINDS: &[&str] = &[
    "song", "video", "movie", "film", "artist", "band", "album", "book", "file", "game", "app",
    "word", "product",
];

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
    let to = [
        " on th",
        " in th",
        " in here",
        " on my ",
        " in my ",
        " di sini",
        " di halaman",
    ]
    .iter()
    .filter_map(|w| rest.find(w))
    .chain(rest.rfind(" di ").filter(|_| rest.ends_with(" ini")))
    .min()
    .unwrap_or(rest.len());
    let text = goal
        .get(from..from + to)?
        .trim()
        .trim_matches(['"', '.', '?']);
    // "the song yellow": the kind is not a part of the name
    let mut said = text.splitn(3, ' ');
    let text = match (said.next(), said.next(), said.next()) {
        (Some("the"), Some(kind), Some(name)) if KINDS.contains(&kind) => name,
        _ => text.strip_prefix("some ").unwrap_or(text),
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// "jump to cell D45", "go to page 12": the one word with a digit.
fn place(goal: &str) -> Option<String> {
    let to = says(goal, GOTO) && one_step(goal);
    let mut hits = goal
        .split_whitespace()
        .filter(|w| to && w.contains(|c: char| c.is_ascii_digit()));
    let one = hits.next()?.trim_end_matches(['.', '?', '!']);
    hits.next().is_none().then(|| one.to_string())
}

/// "add eggs to this list", "put milk on my list": the thing between the verb and the list.
fn added(goal: &str) -> Option<String> {
    let rest = ["add ", "put ", "tambahkan ", "tambah "]
        .iter()
        .find_map(|v| {
            let at = goal.get(..v.len())?;
            at.eq_ignore_ascii_case(v).then(|| &goal[v.len()..])
        })
        .filter(|_| one_step(goal))?;
    let to = [" to ", " on ", " in ", " into ", " ke ", " di "]
        .iter()
        .filter_map(|w| rest.find(w))
        .min()?;
    Some(rest[..to].trim().to_string()).filter(|t| !t.is_empty())
}

/// "type X in the Y field": the text and the name of the field.
fn fill(goal: &str) -> Option<(String, String)> {
    let verbs = ["type ", "enter ", "write ", "ketik ", "tulis ", "isi "];
    let rest = verbs.iter().find_map(|v| {
        let at = goal.get(..v.len())?;
        at.eq_ignore_ascii_case(v)
            .then(|| goal[v.len()..].trim_end_matches('.'))
    })?;
    let (text, place) = [
        " into the ",
        " in the ",
        " into ",
        " in ",
        " di kolom ",
        " di kotak ",
    ]
    .iter()
    .find_map(|w| rest.rsplit_once(w))
    .filter(|_| one_step(goal))?;
    let name = [" field", " box", " textbox"]
        .iter()
        .find_map(|w| place.strip_suffix(w))
        .or(rest.contains(" di kolom ").then_some(place))
        .or(rest.contains(" di kotak ").then_some(place))?;
    let text = text.trim().trim_matches('"');
    (!text.is_empty()).then(|| (text.to_string(), name.to_string()))
}

/// The number of the one text field that the goal is for, when no control has the name that the
/// goal looks for.
fn only_field(goal: &str, shown: &[Control]) -> Option<usize> {
    const PARTS: &[&str] = &[
        "button", "menu", "link", "tab", "setting", "settings", "option", "icon", "tombol",
    ];
    if !one_step(goal) {
        return None;
    }
    if let Some((_, name)) = fill(goal) {
        let mut hits = (1..)
            .zip(shown)
            .filter(|(_, c)| op::takes_text(&c.role) && words(&c.name) == words(&name));
        let (n, _) = hits.next()?;
        return hits.next().is_none().then_some(n);
    }
    let adds = |c: &Control| op::takes_text(&c.role) && says(&c.name, &["add", "tambah"]);
    let text = place(goal)
        .or_else(|| query(goal))
        .or_else(|| added(goal).filter(|_| shown.iter().any(adds)))?;
    let want = things(&text);
    let part = words(&text).iter().any(|w| PARTS.contains(&w.as_str()));
    let named = shown
        .iter()
        .any(|c| shared(&text, &want, &c.name) > 0 && !op::takes_text(&c.role));
    let mut fields = (1..).zip(shown).filter(|(_, c)| op::takes_text(&c.role));
    let (n, _) = fields.next()?;
    (!part && !named && fields.next().is_none()).then_some(n)
}

/// The number of the one control with a name that the goal says word for word: "sort by date" and
/// "Date". Another control with as many words of the goal leaves the pick to the model.
fn said_name(goal: &str, shown: &[Control]) -> Option<usize> {
    const NOT: &[&str] = &[
        "not", "don", "dont", "no", "never", "without", "except", "instead", "jangan", "tanpa",
        "kecuali",
    ];
    if words(goal).iter().any(|w| NOT.contains(&w.as_str())) {
        return None;
    }
    let want = things(goal);
    let held = |c: &Control| shared(goal, &want, &c.name);
    let full = |c: &Control| {
        let name = words(&c.name);
        !name.is_empty() && name.iter().all(|w| want.contains(w))
    };
    let (n, best) = (1..).zip(shown).find(|(_, c)| full(c))?;
    let alone = (1..)
        .zip(shown)
        .all(|(i, c)| i == n || held(c) < held(best));
    alone.then_some(n)
}

/// The goal wants text in a field. "find the language button" does not: that names `clicked`.
fn needs_text(goal: &str, clicked: &str) -> bool {
    let named = |q: String| shared(&q, &things(&q), clicked) > 0;
    says(goal, TEXT) && !query(goal).is_some_and(named)
}

fn same_names(a: &[Control], b: &[Control]) -> bool {
    a.iter().map(|c| &c.name).eq(b.iter().map(|c| &c.name))
}

/// Two controls the goal cannot tell apart: they hold the same goal words, and no word is left
/// that could help the model to pick.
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
    if first.0.is_empty() || first.0.contains(&false) {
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
        // the window that was in front when the task started
        lock: Lock,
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
        if let Some(l) = lock.filter(|l| *l != Default::default()) {
            run.lock = Some(l);
        }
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
            let known = |c: &Control| shared(goal, &things(goal), &c.name) > 0;
            if !shown.iter().any(known) && !named.is_empty() {
                // text that is on screen but has no control
                let mut read = op::ocr_controls(d, &named);
                read.retain(|c| !never(&c.name) && !failed.iter().any(|f| f.0 == c.name));
                read.append(&mut shown);
                read.truncate(SHOWN);
                shown = read;
            }

            // No listed name holds a word of the goal, so the control can be further down. A scroll
            // changes nothing else, and one question about all of it is cheaper than one for each part.
            let fits = |c: &Control| shared(goal, &things(goal), &c.name) > 0;
            let mut page = vec![0; shown.len()];
            let mut pages = 1;
            while !in_field && !shown.is_empty() && !shown.iter().any(fits) && pages <= 3 {
                let here = router::screen(d);
                if scrolled.contains(&here) {
                    break;
                }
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
                        controls = d.controls().unwrap_or_default();
                        controls.retain(|c| d.enabled(&c.id));
                        for i in ranked(goal, &controls, &failed) {
                            let c = &controls[i];
                            // a toolbar stays in view: its place is the last part
                            let old = (shown.iter().zip(&page)).position(|(o, p)| {
                                *p < pages && o.name == c.name && o.role == c.role
                            });
                            if let Some(old) = old {
                                shown.remove(old);
                                page.remove(old);
                            }
                            shown.push(c.clone());
                            page.push(pages);
                        }
                        pages += 1;
                    }
                    Some(Ok(_)) => {
                        run.steps.pop();
                        break;
                    }
                    Some(Err(_)) => break,
                }
            }
            let unmatched = !shown.iter().any(fits);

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
                page = (shown.iter().zip(&page))
                    .find(|(c, _)| c.id == pick.id)
                    .map_or(vec![pages - 1], |(_, p)| vec![*p]);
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
            // text goes to a field, so a listed one has to be clicked first
            let ready = on.is_some() || in_field || !shown.iter().any(|c| op::takes_text(&c.role));
            if ready && harmless(&Command::Type("a".into())) {
                actions.push("type");
            }
            if harmless(&Command::Press("enter".into())) {
                actions.push("enter");
            }
            if !unmatched {
                actions.push("scroll");
            }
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
                user.push_str(
                    "\nThe field has the focus. Reply with the text for it as {\"text\": \"...\"}.",
                );
            } else {
                user.push_str("\nControls:");
            }
            for (n, c) in shown.iter().enumerate() {
                user.push_str(&format!("\n{}. {}", n + 1, line(c, &shown, front.rect)));
            }
            let req = ChatRequest {
                messages: vec![Message::system(SYSTEM), Message::user(user)],
                tools: Vec::new(),
                // one word is the whole reply: each token more is time
                schema: Some(match ask_text {
                    true => json!({
                        "type": "object",
                        "properties": { "text": { "type": "string", "maxLength": 200 } },
                        "required": ["text"]
                    }),
                    false => {
                        let clicks = (1..=shown.len()).map(|n| format!("click {n}"));
                        let words = actions.iter().filter(|a| **a != "click");
                        let all: Vec<String> = clicks.chain(words.map(|a| a.to_string())).collect();
                        json!({ "type": "string", "enum": all })
                    }
                }),
            };

            hooks.status(t(lang, "pill.thinking"));
            let estimate = estimate_tokens(&req);
            let (mut text, mut usage) = (String::new(), None);
            let last_name = clicked.last().map_or("", String::as_str);
            // the text of a search is in the goal, and Enter ends it: neither needs a model
            let send = in_field && typed && submits(goal, last_name) && actions.contains(&"enter");
            let own = match (ask_text, send) {
                (true, _) if !says(goal, AND) => fill(goal)
                    .filter(|(_, name)| words(name) == words(last_name))
                    .map(|(text, _)| text)
                    .or_else(|| place(goal))
                    .or_else(|| query(goal))
                    .or_else(|| added(goal).filter(|_| says(last_name, &["add", "tambah"])))
                    .map(|q| json!({ "action": "type", "number": 0, "text": q }).to_string()),
                (_, true) => Some(json!({ "action": "enter", "number": 0 }).to_string()),
                _ if in_field => None,
                _ => only_field(goal, &shown)
                    .filter(|_| history.is_empty())
                    .or_else(|| said_name(goal, &shown))
                    // a second click on it is for the model to decide
                    .filter(|n| !clicked.contains(&shown[n - 1].name))
                    .map(|n| json!({ "action": "click", "number": n }).to_string()),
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

            let mut reply = answer(&text).unwrap_or_default();
            if ask_text && reply["action"].is_null() && reply["text"].is_string() {
                reply["action"] = "type".into();
            }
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
            // the next turn asks for the text alone
            if action == "type" && reply["text"].is_null() {
                (in_field, typed) = (true, false);
                continue;
            }
            let nth = (reply["number"].as_u64()).and_then(|n| (n as usize).checked_sub(1));
            let mut picked = nth.and_then(|n| shown.get(n)).cloned();
            if let Some(c) = picked.clone().filter(|_| pages > 1 && action == "click") {
                for _ in page[nth.unwrap_or(0)]..pages - 1 {
                    let here = router::screen(d);
                    let _ = d.scroll(Dir::Up, DEFAULT_SCROLL);
                    router::wait_change(d, &here, 400).await;
                }
                // the places are new after a scroll
                controls = d.controls().unwrap_or_default();
                controls.retain(|c| d.enabled(&c.id));
                let same = |o: &&Control| o.name == c.name && o.role == c.role;
                picked = controls.iter().find(same).cloned();
            }
            let screen = router::screen(d);
            let cmd = match (action, reply["text"].as_str(), &picked) {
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
                let Some(target) = picked else {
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
                                || needs_text(goal, &target.name)
                                    && d.focused().is_some_and(field));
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
                        if matches!(cmd, Command::Type(_)) {
                            typed = true;
                            let field = clicked.last().map_or("", String::as_str);
                            // no other step is in the goal, and this field needs no Enter
                            if in_field && one_step(goal) && !submits(goal, field) {
                                return done(run.steps);
                            }
                        }
                        if matches!(cmd, Command::Press(_)) {
                            // Enter after the text of a search ends a goal of one step
                            let field = clicked.last().map_or("", String::as_str);
                            let sent = typed && submits(goal, field) && one_step(goal);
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
            ("find the song yellow in this playlist", "yellow"),
            ("look for the beatles", "the beatles"),
            ("look up rina in my contacts", "rina"),
            ("cari sepatu merah di toko ini", "sepatu merah"),
        ] {
            assert_eq!(query(goal).as_deref(), Some(text), "{goal}");
        }
        assert!(needs_text("find cats on this page", "Search box"));
        assert!(!needs_text("find the language button", "Language"));
        assert_eq!(query("write my research on this page"), None);
        assert_eq!(query("search"), None);
        assert_eq!(query("open the menu"), None);
        assert_eq!(
            place("jump to cell D45 in this sheet").as_deref(),
            Some("D45")
        );
        assert_eq!(place("go to page 2 of 12"), None);
        assert_eq!(added("put milk on this list").as_deref(), Some("milk"));
        assert_eq!(added("add a note"), None);
        let filled = fill("type a@b.com in the to field").unwrap();
        assert_eq!(filled, ("a@b.com".to_string(), "to".to_string()));
        assert_eq!(fill("write the text in two columns"), None);
        let mut list = [c("Menu"), c("Destination")];
        list[1].role = "Edit".into();
        assert_eq!(only_field("find flights on this site", &list), Some(2));
        assert_eq!(only_field("find the language button", &list), None);
        assert_eq!(only_field("find the menu", &list), None);
        let list = [c("Name"), c("Date"), c("Date taken"), c("Call")];
        assert_eq!(said_name("sort by date", &list[..2]), Some(2));
        assert_eq!(said_name("sort by date", &list), None);
        assert_eq!(said_name("sort by name, not by date", &list[..2]), None);
        assert_eq!(said_name("stop them from calling me", &list), None);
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
        assert_eq!(answer("\"click 3\"").unwrap()["number"], 3);
        assert_eq!(answer("\"stuck\"").unwrap()["action"], "stuck");
    }
}
