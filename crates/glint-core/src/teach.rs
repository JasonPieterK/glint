//! "Watch me, then repeat": turns the user's clicks and keys into steps and replays them
//! without a model. A step names its program and element, never a screen position.
use crate::commands::{self, Command};
use crate::desktop::{Button, Control, Desktop, Found, NOT_CLICKED, WindowInfo};
use crate::i18n::t;
use crate::safety::{Risk, UiHooks, classify_in};
use glint_win::observe::{Element, Event};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Looks for a step's program and element before a replay gives up: 25 x 200 ms.
pub const TRIES: u32 = 25;
const LOOK_EVERY: Duration = Duration::from_millis(200);
const DOUBLE_MS: u32 = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub app: String,
    pub name: String,
    pub role: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Step {
    Click {
        on: Target,
        #[serde(default)]
        right: bool,
        #[serde(default)]
        double: bool,
    },
    Type {
        on: Target,
        text: String,
    },
    Key {
        on: Target,
        chord: String,
    },
    /// The user does this one: a password or a key that cannot be replayed. Nothing is stored.
    Manual {
        on: Target,
    },
}

impl Step {
    pub fn on(&self) -> &Target {
        match self {
            Step::Click { on, .. }
            | Step::Type { on, .. }
            | Step::Key { on, .. }
            | Step::Manual { on } => on,
        }
    }

    pub fn describe(&self) -> String {
        let on = self.on();
        let at = format!("{} \"{}\" in {}", on.role, on.name, on.app);
        match self {
            Step::Click { right: true, .. } => format!("right click {at}"),
            Step::Click { double: true, .. } => format!("double click {at}"),
            Step::Click { .. } => format!("click {at}"),
            Step::Type { text, .. } => format!("type \"{text}\" in {at}"),
            Step::Key { chord, .. } => format!("press {chord} in {}", on.app),
            Step::Manual { .. } => format!("do it yourself: the password or key in {at}"),
        }
    }
}

/// Programs that ask for passwords without telling Windows. Nothing typed there is kept.
fn hides_input(app: &str) -> bool {
    let a = app.to_lowercase();
    [
        "windowsterminal",
        "cmd.exe",
        "powershell",
        "pwsh",
        "conhost",
        "openssh",
        "ssh.exe",
        "putty",
        "wsl",
        "bash",
        "mintty",
        "wezterm",
        "alacritty",
        "keepass",
        "bitwarden",
        "1password",
    ]
    .iter()
    .any(|p| a.contains(p))
}

fn secret_field(el: &Element) -> bool {
    let n = el.name.to_lowercase();
    let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).collect();
    el.secret
        || hides_input(&el.app)
        || [
            "password",
            "passcode",
            "passphrase",
            "kata sandi",
            "sandi",
            "secret",
            "token",
            "api key",
            "card number",
            "nomor kartu",
            "security code",
        ]
        .iter()
        .any(|p| n.contains(p))
        || words
            .iter()
            .any(|w| ["pin", "cvv", "cvc", "otp"].contains(w))
}

/// Text that reads as a key or a card number, whatever field it went to.
fn secret_text(text: &str) -> bool {
    let token = text.split_whitespace().any(|w| {
        w.len() >= 16
            && (["sk-", "ghp_", "gho_", "github_pat_", "xox", "AKIA", "AIza", "eyJ"]
                .iter()
                .any(|p| w.starts_with(p))
                // long, mixed and without word breaks
                || (w.len() >= 24
                    && !w.contains(['/', '\\', '.'])
                    && w.chars().any(|c| c.is_ascii_digit())
                    && w.chars().any(|c| c.is_ascii_lowercase())
                    && w.chars().any(|c| c.is_ascii_uppercase())))
    });
    let digits: Vec<u32> = text
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .map(|c| c.to_digit(10))
        .collect::<Option<_>>()
        .unwrap_or_default();
    let luhn = (13..=19).contains(&digits.len())
        && digits
            .iter()
            .rev()
            .enumerate()
            .map(|(i, &d)| {
                if i % 2 == 1 {
                    d * 2 % 9 + 9 * u32::from(d == 9)
                } else {
                    d
                }
            })
            .sum::<u32>()
            % 10
            == 0;
    token || luhn
}

fn target(el: &Element) -> Target {
    Target {
        app: el.app.clone(),
        name: el.name.clone(),
        role: el.role.clone(),
    }
}

#[derive(Default)]
pub struct Recorder {
    steps: Vec<Step>,
    /// After a password, keys stay unrecorded until a click, Tab or Enter leaves the field.
    hiding: bool,
    last_click: u32,
}

impl Recorder {
    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    fn manual(&mut self, on: Target) {
        if !matches!(self.steps.last(), Some(Step::Manual { .. })) {
            self.steps.push(Step::Manual { on });
        }
    }

    fn hide(&mut self, on: Target) {
        self.hiding = true;
        // what was already typed there goes too
        while matches!(self.steps.last(), Some(Step::Type { on: o, .. }) if *o == on) {
            self.steps.pop();
        }
        // the replay cannot see a password field, so the click into it goes too
        if matches!(self.steps.last(), Some(Step::Click { on: o, .. }) if *o == on) {
            self.steps.pop();
        }
        self.manual(on);
    }

    pub fn push(&mut self, ev: Event) {
        if self.steps.len() >= crate::workflows::MAX_STEPS {
            return;
        }
        match ev {
            Event::Click { el, right, at_ms } => {
                self.hiding = false;
                let on = target(&el);
                let again = at_ms.wrapping_sub(self.last_click) <= DOUBLE_MS;
                self.last_click = at_ms;
                if let Some(Step::Click {
                    on: o,
                    right: false,
                    double,
                }) = self.steps.last_mut()
                    && again
                    && !right
                    && !*double
                    && *o == on
                {
                    *double = true;
                    return;
                }
                self.steps.push(Step::Click {
                    on,
                    right,
                    double: false,
                });
            }
            Event::Char { el, c } => {
                if self.hiding || secret_field(&el) {
                    return self.hide(target(&el));
                }
                let on = target(&el);
                match self.steps.last_mut() {
                    Some(Step::Type { on: o, text }) if *o == on => text.push(c),
                    _ => self.steps.push(Step::Type {
                        on,
                        text: c.to_string(),
                    }),
                }
                if let Some(Step::Type { on, text }) = self.steps.last()
                    && secret_text(text)
                {
                    let on = on.clone();
                    self.hide(on);
                }
            }
            Event::Key { el, chord } => {
                let on = target(&el);
                let leaves = chord.ends_with("tab") || chord.ends_with("enter");
                if (self.hiding || secret_field(&el)) && !leaves {
                    // no backspaces or arrows from a password field
                    return self.hide(on);
                }
                self.hiding = false;
                if chord == "backspace"
                    && let Some(Step::Type { on: o, text }) = self.steps.last_mut()
                    && *o == on
                {
                    text.pop();
                    if text.is_empty() {
                        self.steps.pop();
                    }
                    return;
                }
                if chord.ends_with('?') {
                    return self.manual(on);
                }
                self.steps.push(Step::Key { on, chord });
            }
        }
    }

    pub fn finish(self) -> Vec<Step> {
        self.steps
    }
}

/// What a replayed step can cost, as taught. Anything but `Other` asks first, also in autonomous
/// mode.
pub fn risk(step: &Step) -> Risk {
    let on = step.on();
    let found = Found {
        name: on.name.clone(),
        role: on.role.clone(),
    };
    let front = WindowInfo {
        app: on.app.clone(),
        ..Default::default()
    };
    risk_in(step, Some(&found), &front)
}

fn risk_in(step: &Step, found: Option<&Found>, front: &WindowInfo) -> Risk {
    match step {
        Step::Click { on, .. } => {
            let click = Command::Click(commands::Target::Name(on.name.clone()));
            classify_in(&click, Some(&on.name), None, front)
        }
        Step::Key { chord, .. } => classify_in(&Command::Press(chord.clone()), None, found, front),
        Step::Type { text, .. } => classify_in(&Command::Type(text.clone()), None, found, front),
        Step::Manual { .. } => Risk::Other,
    }
}

async fn allowed(risk: Risk, step: &Step, hooks: &dyn UiHooks, lang: &str) -> Result<(), String> {
    let q = format!("{} {}", t(lang, risk.key()), step.describe());
    match risk == Risk::Other || hooks.approve(&q, risk).await {
        true => Ok(()),
        false => Err(t(lang, "error.declined").into()),
    }
}

/// Ask again when the screen now makes the step cost more than it did as taught: the page is a
/// payment page, or another element has the keyboard.
async fn recheck(
    step: &Step,
    d: &dyn Desktop,
    hooks: &dyn UiHooks,
    lang: &str,
) -> Result<(), String> {
    let found = matches!(step, Step::Key { .. })
        .then(|| d.focused())
        .flatten();
    let now = risk_in(step, found.as_ref(), &d.foreground().unwrap_or_default());
    match now < risk(step) {
        true => allowed(now, step, hooks, lang).await,
        false => Ok(()),
    }
}

fn is_item(role: &str) -> bool {
    matches!(role, "ListItem" | "TreeItem" | "CheckBox")
}

/// The one control a target means, `skip` rows further down for "the next item".
/// Err says why the replay cannot be sure.
fn find<'a>(on: &Target, controls: &'a [Control], skip: usize) -> Result<&'a Control, String> {
    let mut same: Vec<&Control> = controls.iter().filter(|c| c.role == on.role).collect();
    same.sort_by_key(|c| (c.rect.top, c.rect.left));
    let named: Vec<&Control> = same.iter().copied().filter(|c| c.name == on.name).collect();
    // a nameless field is certain only when it is the only one of its kind
    let hit = match named[..] {
        [one] => one,
        [] => return Err(format!("I cannot find {} \"{}\".", on.role, on.name)),
        _ => {
            return Err(format!(
                "There is more than one {} \"{}\".",
                on.role, on.name
            ));
        }
    };
    if skip == 0 {
        return Ok(hit);
    }
    // rows of the same list share a left edge
    same.retain(|c| (c.rect.left - hit.rect.left).abs() < 20);
    let at = same.iter().position(|c| c.id == hit.id).unwrap_or(0);
    same.get(at + skip)
        .copied()
        .ok_or_else(|| "There is no next item in the list.".into())
}

/// Wait until the program of the step is in front and its element is there.
async fn look(
    on: &Target,
    element: bool,
    skip: usize,
    d: &dyn Desktop,
    hooks: &dyn UiHooks,
    tries: u32,
) -> Result<Option<Control>, String> {
    let mut why = String::new();
    for i in 0..tries.max(1) {
        if i > 0 {
            tokio::time::sleep(LOOK_EVERY).await;
        }
        if hooks.stop().is_set() {
            return Err("Stopped.".into());
        }
        let front = d.foreground().map(|w| w.app).unwrap_or_default();
        if !front.eq_ignore_ascii_case(&on.app) {
            why = format!("{} is not in front.", on.app);
            continue;
        }
        if !element {
            return Ok(None);
        }
        match find(on, &d.controls().unwrap_or_default(), skip) {
            Ok(c) if d.enabled(&c.id) => return Ok(Some(c.clone())),
            Ok(_) => why = format!("{} \"{}\" is disabled.", on.role, on.name),
            Err(e) => why = e,
        }
    }
    Err(why)
}

fn press(c: &Control, right: bool, double: bool, d: &dyn Desktop) -> Result<(), String> {
    if !right && !double {
        match d.invoke(&c.id) {
            Ok(()) => return Ok(()),
            Err(e) if e == NOT_CLICKED => return Err(e),
            Err(_) => {}
        }
    }
    let (x, y) = d.point_of(&c.id)?.unwrap_or_else(|| c.rect.center());
    let button = if right { Button::Right } else { Button::Left };
    d.click(x, y, button, double)
}

/// Replay taught steps. `item` 0 repeats them as taught; 1 uses the next list item, and so on.
/// Each step is checked before it runs, and the first mismatch stops the replay.
pub async fn replay(
    steps: &[Step],
    item: usize,
    d: &dyn Desktop,
    hooks: &dyn UiHooks,
    lang: &str,
    tries: u32,
) -> Result<(), String> {
    let item_step = steps
        .iter()
        .position(|s| matches!(s, Step::Click { on, .. } if is_item(&on.role)));
    if item > 0 && item_step.is_none() {
        return Err("These steps pick no list item, so there is no next one.".into());
    }
    let mut at: Option<&Target> = None;
    for (i, step) in steps.iter().enumerate() {
        let fail = |e: String| format!("Step {} of {}: {e} I stopped.", i + 1, steps.len());
        allowed(risk(step), step, hooks, lang).await?;
        let on = step.on();
        match step {
            Step::Click { right, double, .. } => {
                let skip = if Some(i) == item_step { item } else { 0 };
                let c = look(on, true, skip, d, hooks, tries).await.map_err(fail)?;
                recheck(step, d, hooks, lang).await?;
                if let Some(c) = c {
                    press(&c, *right, *double, d).map_err(fail)?;
                }
            }
            Step::Type { text, .. } => {
                // give the field the keyboard unless the step before already worked in it
                let there = at == Some(on);
                let c = look(on, !there, 0, d, hooks, tries).await.map_err(fail)?;
                if let Some(c) = c {
                    press(&c, false, false, d).map_err(fail)?;
                }
                d.type_text(text).map_err(fail)?;
            }
            Step::Key { chord, .. } => {
                // Win and Alt chords change the window, so the one in front does not matter
                if !chord.starts_with("win+") && !chord.starts_with("alt+tab") {
                    look(on, false, 0, d, hooks, tries).await.map_err(fail)?;
                    recheck(step, d, hooks, lang).await?;
                }
                d.press_key(chord).map_err(fail)?;
            }
            Step::Manual { .. } => {
                let q = format!("{}. Then allow.", step.describe());
                if !hooks.approve(&q, Risk::Other).await {
                    return Err(t(lang, "error.declined").into());
                }
            }
        }
        at = Some(on);
    }
    Ok(())
}

/// Spoken or typed lines of watch mode, English and Indonesian.
#[derive(Clone, Debug, PartialEq)]
pub enum Phrase {
    Start,
    /// Only means something while watching.
    Stop,
    /// Name the steps just watched.
    Save(String),
    /// The last run again, for the next list item.
    Next,
}

pub fn parse(line: &str) -> Option<Phrase> {
    let l = line.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let l = l.strip_suffix(" please").unwrap_or(&l);
    Some(match l {
        "watch me"
        | "watch what i do"
        | "start watching"
        | "watch me and learn"
        | "perhatikan saya"
        | "lihat saya"
        | "ikuti saya"
        | "perhatikan apa yang saya lakukan"
        | "rekam langkah saya" => Phrase::Start,
        "stop watching"
        | "done watching"
        | "i'm done"
        | "i am done"
        | "that's it"
        | "selesai"
        | "sudah selesai"
        | "berhenti memperhatikan"
        | "berhenti merekam langkah" => Phrase::Stop,
        "repeat for the next item"
        | "repeat for the next one"
        | "do it for the next item"
        | "do the next one"
        | "next item"
        | "ulangi untuk item berikutnya"
        | "ulangi untuk yang berikutnya"
        | "lanjut item berikutnya" => Phrase::Next,
        _ => {
            let name = [
                "save steps as ",
                "save that as workflow ",
                "save workflow ",
                "simpan langkah sebagai ",
            ]
            .iter()
            .find_map(|p| l.strip_prefix(p))?;
            Phrase::Save(crate::workflows::clean_name(name)?)
        }
    })
}

#[cfg(test)]
#[path = "teach_tests.rs"]
mod tests;
