//! The agent loop: look at the screen, ask the model, run its tool calls, repeat.
use crate::commands::{self, Command, Target};
use crate::config::AskBefore;
use crate::desktop::{Badge, Button, Control, Desktop, Rect, WindowInfo};
use crate::i18n::t;
use crate::router;
use crate::safety::{
    Risk, StopFlag, UiHooks, classify, classify_in, confirm_destructive, needs_approval,
};
use crate::tools;
use futures_util::StreamExt;
use glint_ai::{ChatEvent, ChatRequest, Message, Provider, Role, ToolCall, estimate_tokens};
use std::time::Duration;

const SYSTEM: &str = "You control a Windows computer for the user. \
Each turn you get a numbered list of controls, usually with a screenshot. Use the tools. \
When there is no screenshot and the list is not enough, call screenshot. \
Click a control by its name or number. To press something use click, not point. Use x and y (0 to 1000) only if no control fits. \
Do one small step at a time and check the new screen. \
Call ask_user if you need information. Call done with a short summary when the goal is complete. \
Never enter passwords or payment details. Do not guess. \nTo type a saved secret write {{secret:NAME}}. Never ask the user to read a secret aloud.";

const BATCH: &str = " You may call several tools in one reply when you are sure of each step, for example click, type_text, press_key.";
const SKIPPED: &str = "Not run: an earlier step did not work as expected.";
const MAX_LISTED: usize = 60;
const MAX_NAME: usize = 40;
/// With this many named controls a screen can go to the model without a picture.
const ENOUGH_CONTROLS: usize = 5;
/// The user gets this long to finish typing before the action runs anyway.
const PAUSE_LIMIT_MS: u64 = 60_000;

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub ask_before: AskBefore,
    pub max_steps: usize,
    pub display: usize,
    pub language: String,
    /// Skip every approval. Set only from a user action in the app.
    pub autonomous: bool,
    /// Names of saved secrets. Never the values.
    pub secret_names: Vec<String>,
    /// Question for a secret use. `{names}` and `{app}` are replaced.
    pub secret_question: String,
    /// Extra user instructions for the model. Kept out of the goal so local tiers can read it.
    pub instructions: String,
    /// Try to finish without the cloud model, and let it batch steps with a check between them.
    pub hybrid: bool,
    /// Let a local provider run the multi-step loop. Every click and key then needs approval.
    pub local_loop: bool,
    /// The user turned off the question before delete or close.
    pub skip_delete_confirm: bool,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            ask_before: AskBefore::default(),
            max_steps: 25,
            display: 0,
            language: "en".into(),
            autonomous: false,
            hybrid: false,
            local_loop: false,
            skip_delete_confirm: false,
            secret_names: Vec::new(),
            instructions: String::new(),
            secret_question: "Type saved secret {names} into {app}?".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Done,
    Stopped,
    StepLimit,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub status: Status,
    /// Summary for Done, message for Failed.
    pub text: String,
    /// Replayable lines of the actions that worked. Feed to `workflows::Workflow`.
    pub steps: Vec<String>,
    /// Model tokens this run used.
    pub tokens: Tokens,
    /// What served each step: `local-command`, `ui-match`, `local-model` or `cloud`.
    pub tiers: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
    /// True when at least one request had no count from the provider.
    pub estimated: bool,
}

pub struct Agent {
    pub cfg: AgentConfig,
}

/// What a command gave back.
#[derive(Debug, Default)]
pub struct Observed {
    pub text: String,
    pub image: Option<Vec<u8>>,
}

fn obs(text: impl Into<String>) -> Result<Observed, String> {
    Ok(Observed {
        text: text.into(),
        image: None,
    })
}

struct Hit {
    x: i32,
    y: i32,
    control: Option<Control>,
}

fn resolve(
    t: &Target,
    d: &dyn Desktop,
    controls: &[Control],
    display: usize,
) -> Result<Hit, String> {
    let at = |c: &Control| {
        let (x, y) = c.rect.center();
        Hit {
            x,
            y,
            control: Some(c.clone()),
        }
    };
    match t {
        Target::Name(n) => {
            let n = n.to_lowercase();
            controls
                .iter()
                .find(|c| c.name.to_lowercase() == n)
                .or_else(|| controls.iter().find(|c| c.name.to_lowercase().contains(&n)))
                .map(at)
                .ok_or_else(|| format!("No control named \"{n}\". Use a number or x and y."))
        }
        Target::Number(n) => controls
            .get((*n as usize).wrapping_sub(1))
            .map(at)
            .ok_or_else(|| format!("No control number {n}.")),
        Target::Pos(x, y) => {
            let r = d.screen_rect(display)?;
            let (px, py) = (r.left + x * r.width() / 1000, r.top + y * r.height() / 1000);
            let control = controls
                .iter()
                .filter(|c| c.rect.contains(px, py))
                .min_by_key(|c| c.rect.width() as i64 * c.rect.height() as i64)
                .cloned();
            Ok(Hit {
                x: px,
                y: py,
                control,
            })
        }
    }
}

/// Name of the control a target lands on, so approval sees what will really be clicked.
pub fn target_name(
    t: &Target,
    d: &dyn Desktop,
    controls: &[Control],
    display: usize,
) -> Option<String> {
    match resolve(t, d, controls, display) {
        Ok(h) => h.control.map(|c| c.name),
        Err(_) => match t {
            Target::Name(n) => Some(n.clone()),
            _ => None,
        },
    }
}

/// Identity of an action, for the repeat guard. A badge number counts as the control it names.
fn action_key(cmd: &Command, d: &dyn Desktop, controls: &[Control], display: usize) -> String {
    match cmd
        .target()
        .and_then(|t| target_name(t, d, controls, display))
    {
        Some(n) if !n.is_empty() => format!("{:?} {n}", std::mem::discriminant(cmd)),
        _ => format!("{cmd:?}"),
    }
}

/// Id of the control a target lands on.
pub fn hit_control(
    t: &Target,
    d: &dyn Desktop,
    controls: &[Control],
    display: usize,
) -> Option<String> {
    resolve(t, d, controls, display).ok()?.control.map(|c| c.id)
}

/// Run one command. Used by the agent and by local commands from the bar.
pub async fn exec(
    cmd: &Command,
    d: &dyn Desktop,
    controls: &[Control],
    display: usize,
) -> Result<Observed, String> {
    match cmd {
        Command::Screenshot => Ok(Observed {
            text: "Screenshot taken.".into(),
            image: Some(d.screenshot(display)?),
        }),
        Command::Zoom { x, y, w, h } => {
            let r = d.screen_rect(display)?;
            let (sw, sh) = (r.width(), r.height());
            let rect = Rect {
                left: r.left + x * sw / 1000,
                top: r.top + y * sh / 1000,
                right: r.left + (x + w) * sw / 1000,
                bottom: r.top + (y + h) * sh / 1000,
            };
            Ok(Observed {
                text: "Zoomed view attached.".into(),
                image: Some(d.crop(rect)?),
            })
        }
        Command::Point(t) => {
            let hit = resolve(t, d, controls, display)?;
            let label = hit.control.map(|c| c.name).unwrap_or_default();
            d.point_at(hit.x, hit.y, &label)?;
            obs("Pointed.")
        }
        Command::Click(t) => {
            let hit = resolve(t, d, controls, display)?;
            // Invoke first: it needs no mouse move. Fall back to a real click.
            if let Some(c) = &hit.control
                && d.invoke(&c.id).is_ok()
            {
                return obs(format!("Clicked {}.", c.name));
            }
            d.click(hit.x, hit.y, Button::Left, false)?;
            obs("Clicked.")
        }
        Command::DoubleClick(t) => {
            let hit = resolve(t, d, controls, display)?;
            d.click(hit.x, hit.y, Button::Left, true)?;
            obs("Double-clicked.")
        }
        Command::RightClick(t) => {
            let hit = resolve(t, d, controls, display)?;
            d.click(hit.x, hit.y, Button::Right, false)?;
            obs("Right-clicked.")
        }
        Command::Type(s) => {
            d.type_text(s)?;
            obs("Typed.")
        }
        Command::Press(k) => {
            d.press_key(k)?;
            obs(format!("Pressed {k}."))
        }
        Command::Scroll { dir, amount } => {
            d.scroll(*dir, *amount)?;
            obs("Scrolled.")
        }
        Command::Open(n) => {
            d.open_app(n)?;
            if n.starts_with("ms-settings:") || n.starts_with("shell:") {
                obs("Opened.")
            } else {
                obs(format!("Opened {n}."))
            }
        }
        Command::OpenUrl(u) => {
            d.open_url(u)?;
            obs("Opened the address.")
        }
        Command::Wait(ms) => {
            tokio::time::sleep(Duration::from_millis(*ms)).await;
            obs("Waited.")
        }
        Command::Label(text) => {
            let r = d.screen_rect(display)?;
            d.point_at(r.left + r.width() / 2, r.top + r.height() * 2 / 5, text)?;
            obs("Labeled.")
        }
        Command::ShowNumbers => {
            let badges: Vec<Badge> = controls
                .iter()
                .enumerate()
                .map(|(i, c)| Badge {
                    number: i as u32 + 1,
                    rect: c.rect,
                })
                .collect();
            let n = badges.len();
            d.show_badges(badges)?;
            obs(format!("Showing {n} numbers."))
        }
        Command::HideNumbers => {
            d.hide_badges();
            obs("Numbers hidden.")
        }
        Command::ExpectSelected(name) => {
            let n = name.to_lowercase();
            let ok = controls
                .iter()
                .any(|c| c.name.to_lowercase().contains(&n) && c.selected == Some(true));
            if ok {
                obs(format!("{name} is selected."))
            } else {
                Err(format!("{name} is not selected."))
            }
        }
        Command::Record(start) => {
            d.record_screen(*start)?;
            obs(if *start {
                "Recording started."
            } else {
                "Recording stopped."
            })
        }
    }
}

/// True when `w` looks like a window of the target. An empty name means any browser.
fn is_window_of(name: &str, w: &WindowInfo) -> bool {
    let text = format!("{} {}", w.app, w.title).to_lowercase();
    let has = |all: &[&str]| all.iter().any(|p| text.contains(p));
    let name = name.to_lowercase();
    match name.as_str() {
        "" => has(&["chrome", "msedge", "firefox", "brave", "opera"]),
        "kalkulator" => has(&["calc", "kalkulator"]),
        "file explorer" | "file manager" => has(&["explorer.exe"]),
        "pengaturan" => has(&["settings", "pengaturan"]),
        n if n.starts_with("ms-settings:") => has(&["settings", "pengaturan"]),
        n if n.starts_with("shell:") => has(&["explorer.exe"]),
        n if n.ends_with(".msc") => has(&["mmc.exe"]),
        "cmd.exe" | "powershell.exe" => has(&[&name, "windowsterminal"]),
        n => n
            .trim_end_matches(".exe")
            .split_whitespace()
            .all(|p| text.contains(p)),
    }
}

/// After a chain step, wait until what it opened is in front, so the next step lands there.
pub async fn settle(
    cmd: &Command,
    d: &dyn Desktop,
    before: Option<WindowInfo>,
    stop: &StopFlag,
) -> Result<(), String> {
    let name = match cmd {
        Command::Open(n) => n.as_str(),
        Command::OpenUrl(_) => "",
        _ => {
            tokio::time::sleep(Duration::from_millis(400)).await;
            return Ok(());
        }
    };
    let id = |w: &WindowInfo| (w.app.clone(), w.title.clone());
    let before = before.as_ref().map(id);
    let mut last = None;
    for tick in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if stop.is_set() {
            return Ok(());
        }
        let now = d.foreground().ok();
        let key = now.as_ref().map(id);
        let changed = key.is_some() && key != before && key == last;
        // already in front: nothing changes, so go on after 3 seconds
        if changed || tick >= 15 && now.as_ref().is_some_and(|w| is_window_of(name, w)) {
            tokio::time::sleep(Duration::from_millis(800)).await;
            return Ok(());
        }
        last = key;
    }
    Err("The window did not come to the front. I stopped there.".into())
}

/// Run a local command: read the controls first, then `exec`.
pub async fn run_local(cmd: &Command, d: &dyn Desktop, display: usize) -> Result<Observed, String> {
    let controls = d.controls().unwrap_or_default();
    exec(cmd, d, &controls, display).await
}

/// Number, short name and role of each named, visible control. Numbers match `controls`.
pub fn describe(controls: &[Control]) -> (String, usize) {
    let mut s = String::from("Controls:");
    let mut listed = 0;
    for (i, c) in controls.iter().enumerate() {
        let name: String = c
            .name
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(MAX_NAME)
            .collect();
        if name.is_empty() || c.rect.width() <= 0 || c.rect.height() <= 0 {
            continue;
        }
        s.push_str(&format!("\n{}. {} [{}]", i + 1, name.trim_end(), c.role));
        listed += 1;
        if listed == MAX_LISTED {
            break;
        }
    }
    (s, listed)
}

fn fail(text: impl Into<String>, steps: Vec<String>) -> Outcome {
    Outcome {
        status: Status::Failed,
        text: text.into(),
        steps,
        tokens: Tokens::default(),
        tiers: Vec::new(),
    }
}

impl Agent {
    pub fn new(cfg: AgentConfig) -> Self {
        Self { cfg }
    }

    fn out(&self, status: Status, key: &str, steps: Vec<String>) -> Outcome {
        Outcome {
            status,
            text: t(&self.cfg.language, key).to_string(),
            steps,
            tokens: Tokens::default(),
            tiers: Vec::new(),
        }
    }

    /// Wait while the user types. False when stopped meanwhile.
    async fn wait_for_typing(&self, d: &dyn Desktop, hooks: &dyn UiHooks) -> bool {
        let mut waited = 0;
        while d.user_active_since(1500) && waited < PAUSE_LIMIT_MS {
            if hooks.stop().is_set() {
                return false;
            }
            hooks.status(t(&self.cfg.language, "pill.paused"));
            tokio::time::sleep(Duration::from_millis(250)).await;
            waited += 250;
        }
        !hooks.stop().is_set()
    }

    /// Check, approve and run one command. None means the run was stopped.
    #[allow(clippy::too_many_arguments)]
    async fn act(
        &self,
        cmd: Command,
        d: &dyn Desktop,
        hooks: &dyn UiHooks,
        controls: &[Control],
        steps: &mut Vec<String>,
        // A local model never deletes or discards without a yes, autonomous or not.
        local: bool,
        // The local multi-step loop: every click and key needs a yes.
        ask_all: bool,
    ) -> Option<Result<Observed, String>> {
        let display = self.cfg.display;
        if cmd.is_input() {
            if !self.wait_for_typing(d, hooks).await {
                return None;
            }
            let name = cmd
                .target()
                .and_then(|t| target_name(t, d, controls, display));
            let front = d.foreground().unwrap_or_default();
            let risk = classify_in(&cmd, name.as_deref(), &front);
            let app = front.app;
            let secrets = match &cmd {
                Command::Type(t) => crate::safety::secret_names(t),
                _ => Vec::new(),
            };
            if !self.cfg.autonomous && !secrets.is_empty() {
                let q = self
                    .cfg
                    .secret_question
                    .replace("{names}", &secrets.join(", "))
                    .replace("{app}", &app);
                if !hooks.approve(&q, risk).await {
                    if hooks.stop().is_set() {
                        return None;
                    }
                    return Some(Err(t(&self.cfg.language, "error.declined").to_string()));
                }
            }
            if ask_all
                || (local && risk == Risk::Delete)
                || confirm_destructive(risk, self.cfg.skip_delete_confirm)
                || (!self.cfg.autonomous && needs_approval(self.cfg.ask_before, risk))
            {
                let what = cmd.to_line().unwrap_or_default();
                let q = format!("{} {}", t(&self.cfg.language, risk.key()), what);
                if !hooks.approve(q.trim(), risk).await {
                    if hooks.stop().is_set() {
                        return None;
                    }
                    return Some(Err(t(&self.cfg.language, "error.declined").to_string()));
                }
            }
        }
        let result = exec(&cmd, d, controls, display).await;
        if result.is_ok()
            && let Some(line) = cmd.to_line()
        {
            steps.push(line);
        }
        Some(result)
    }

    pub async fn run(
        &self,
        goal: &str,
        provider: &dyn Provider,
        desktop: &dyn Desktop,
        hooks: &dyn UiHooks,
    ) -> Outcome {
        self.run_with_local(goal, provider, None, desktop, hooks)
            .await
    }

    /// `local` is a small model that may take single clicks before `provider` is asked.
    pub async fn run_with_local(
        &self,
        goal: &str,
        provider: &dyn Provider,
        local: Option<&dyn Provider>,
        desktop: &dyn Desktop,
        hooks: &dyn UiHooks,
    ) -> Outcome {
        let mut tokens = Tokens::default();
        let mut tiers = Vec::new();
        let is_local = provider.is_local();
        // Without the opt-in, a local provider only gets the single pick of the cheap tier.
        let pick_only = is_local && !self.cfg.local_loop;
        let small = if pick_only {
            Some(provider)
        } else {
            local.filter(|_| self.cfg.hybrid && !is_local)
        };
        let cheap = self.cheap(goal, small, is_local, desktop, hooks, &mut tiers);
        let mut out = match cheap.await {
            Some(out) => out,
            None if pick_only => self.out(Status::Stopped, "error.need_cloud", Vec::new()),
            None => {
                self.turns(goal, provider, desktop, hooks, &mut tokens, &mut tiers)
                    .await
            }
        };
        out.tokens = tokens;
        out.tiers = tiers;
        out
    }

    /// Tiers that need no cloud model. None passes the goal on.
    async fn cheap(
        &self,
        goal: &str,
        small: Option<&dyn Provider>,
        is_local: bool,
        desktop: &dyn Desktop,
        hooks: &dyn UiHooks,
        tiers: &mut Vec<&'static str>,
    ) -> Option<Outcome> {
        let mut steps: Vec<String> = Vec::new();
        let done = |text, steps| Outcome {
            status: Status::Done,
            text,
            steps,
            tokens: Tokens::default(),
            tiers: Vec::new(),
        };
        if hooks.stop().is_set() {
            return Some(self.out(Status::Stopped, "pill.stopped", steps));
        }
        let is_app = |n: &str| desktop.is_app(n);
        // Joined built-in commands need no model either. Stop on the first failure.
        if let Some(chain) = commands::parse_chain(goal, &is_app) {
            let mut text = String::new();
            for (i, cmd) in chain.iter().enumerate() {
                let controls = match cmd.target() {
                    Some(_) => desktop.controls().unwrap_or_default(),
                    None => Vec::new(),
                };
                let before = desktop.foreground().ok();
                let act = self.act(
                    cmd.clone(),
                    desktop,
                    hooks,
                    &controls,
                    &mut steps,
                    is_local,
                    false,
                );
                match act.await {
                    None => return Some(self.out(Status::Stopped, "pill.stopped", steps)),
                    Some(Err(e)) => return Some(fail(e, steps)),
                    Some(Ok(o)) => text = o.text,
                }
                tiers.push("local-command");
                if i + 1 < chain.len()
                    && let Err(e) = settle(cmd, desktop, before, hooks.stop()).await
                {
                    return Some(fail(e, steps));
                }
            }
            return Some(done(text, steps));
        }
        // A goal that is a plain local command needs no model. If it fails, only a cloud model
        // gets the goal: a small local model flails on it.
        if let Some(
            cmd @ (Command::Open(_)
            | Command::OpenUrl(_)
            | Command::Scroll { .. }
            | Command::Press(_)
            | Command::Type(_)),
        ) = commands::local(goal, &is_app)
        {
            // a model must not type the text a second time
            let typing = matches!(cmd, Command::Type(_));
            let act = self.act(cmd, desktop, hooks, &[], &mut steps, is_local, false);
            match act.await {
                None => return Some(self.out(Status::Stopped, "pill.stopped", steps)),
                Some(Ok(o)) => {
                    tiers.push("local-command");
                    return Some(done(o.text, steps));
                }
                Some(Err(e))
                    if is_local || typing || e == t(&self.cfg.language, "error.declined") =>
                {
                    return Some(fail(e, steps));
                }
                Some(Err(_)) => return None,
            }
        }
        // "click NAME" with one exact match needs no model, hybrid or not.
        let controls = desktop.controls().unwrap_or_default();
        let (i, tier) = match router::named_click(goal, &controls) {
            Some(i) => (i, "ui-match"),
            None => {
                let small = small?;
                let (list, _) = describe(&controls);
                let i = router::local_pick(small, goal, &list, &controls).await?;
                // A small model never gets to do something risky.
                let click = Command::Click(Target::Name(controls[i].name.clone()));
                if classify(&click, Some(&controls[i].name), "") != Risk::Other {
                    return None;
                }
                (i, "local-model")
            }
        };
        let name = controls[i].name.clone();
        // By number for the run, by name for a saved workflow.
        match self
            .act(
                Command::Click(Target::Number(i as u32 + 1)),
                desktop,
                hooks,
                &controls,
                &mut steps,
                is_local,
                false,
            )
            .await
        {
            None => Some(self.out(Status::Stopped, "pill.stopped", steps)),
            Some(Ok(o)) => {
                // A model's pick counts only if the screen reacted.
                if tier == "local-model"
                    && describe(&desktop.controls().unwrap_or_default()).0 == describe(&controls).0
                {
                    return None;
                }
                tiers.push(tier);
                Some(done(o.text, vec![format!("click {name}")]))
            }
            Some(Err(e)) if e == t(&self.cfg.language, "error.declined") => Some(fail(e, steps)),
            Some(Err(_)) => None,
        }
    }

    async fn turns(
        &self,
        goal: &str,
        provider: &dyn Provider,
        desktop: &dyn Desktop,
        hooks: &dyn UiHooks,
        tokens: &mut Tokens,
        tiers: &mut Vec<&'static str>,
    ) -> Outcome {
        let mut steps: Vec<String> = Vec::new();
        // The system prompt and the tools never change during a run, so providers can cache them.
        let mut system = SYSTEM.to_string();
        if !self.cfg.secret_names.is_empty() {
            system.push_str(&format!(
                " Saved secrets: {}.",
                self.cfg.secret_names.join(", ")
            ));
        }
        if self.cfg.hybrid {
            system.push_str(BATCH);
        }
        let mut msgs = vec![Message::system(system)];
        let tool_defs = tools::tool_list();
        let mut extra_images: Vec<Vec<u8>> = Vec::new();
        let mut last_list = String::new();
        // True when the last turn only clicked listed controls and every click worked.
        let mut list_may_do = false;
        let is_local = provider.is_local();
        // The last action and how often in a row the model asked for it.
        let (mut last_action, mut repeats) = (String::new(), 0);

        for turn in 0..self.cfg.max_steps {
            if hooks.stop().is_set() {
                return self.out(Status::Stopped, "pill.stopped", steps);
            }
            hooks.status(t(&self.cfg.language, "pill.looking"));
            let controls = desktop.controls().unwrap_or_default();
            let (list, listed) = describe(&controls);
            // No picture when the clicks visibly changed a control list that is rich enough.
            let text_only =
                turn > 0 && list_may_do && listed >= ENOUGH_CONTROLS && list != last_list;

            // Only the newest screen goes to the model. Old pictures and control lists cost tokens.
            for m in &mut msgs {
                m.images.clear();
                if m.role == Role::User
                    && let Some(at) = m.text.rfind("\nControls:")
                {
                    m.text.truncate(at);
                }
            }
            let head = if turn == 0 {
                match self.cfg.instructions.trim() {
                    "" => format!("Goal: {goal}"),
                    extra => format!("Goal: {goal}\nUser instructions: {extra}"),
                }
            } else {
                "Screen now.".to_string()
            };
            let note = if text_only {
                " No screenshot this time."
            } else {
                ""
            };
            let mut user = Message::user(format!("{head}{note}\n{list}"));
            if !text_only {
                user = match desktop.agent_screenshot(self.cfg.display) {
                    Ok(shot) => user.with_image(shot),
                    Err(e) => return fail(e, steps),
                };
            }
            for img in extra_images.drain(..) {
                user = user.with_image(img);
            }
            msgs.push(user);
            last_list = list;

            hooks.status(t(&self.cfg.language, "pill.thinking"));
            let req = ChatRequest {
                messages: msgs.clone(),
                tools: tool_defs.clone(),
            };
            let estimate = estimate_tokens(&req);
            let mut stream = match provider.chat(req).await {
                Ok(s) => s,
                Err(e) => return fail(e.to_string(), steps),
            };
            let (mut text, mut calls, mut results) = (String::new(), Vec::new(), Vec::new());
            let mut usage = None;
            list_may_do = true;
            // Set once a batched step misses. The rest of the reply is then skipped.
            let mut off_track = false;
            let app_before = desktop.foreground().map(|w| w.app).unwrap_or_default();
            // Each call runs as soon as it is complete, while the rest of the reply still streams.
            while let Some(ev) = stream.next().await {
                match ev {
                    ChatEvent::TextDelta(s) => text.push_str(&s),
                    ChatEvent::Usage { input, output } => usage = Some((input, output)),
                    ChatEvent::Done => break,
                    ChatEvent::Error(e) => return fail(e, steps),
                    ChatEvent::ToolCall(call) => {
                        let args = &call.arguments;
                        let reply = match call.name.as_str() {
                            _ if off_track => SKIPPED.to_string(),
                            "done" => {
                                let summary = args
                                    .get("summary")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                let summary = if summary.is_empty() {
                                    t(&self.cfg.language, "pill.done").to_string()
                                } else {
                                    summary
                                };
                                count(tokens, usage, estimate, &text, &calls);
                                return Outcome {
                                    status: Status::Done,
                                    text: summary,
                                    steps,
                                    tokens: Tokens::default(),
                                    tiers: Vec::new(),
                                };
                            }
                            "ask_user" => {
                                list_may_do = false;
                                let q = args
                                    .get("question")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string();
                                match hooks.ask(&q).await {
                                    Some(a) => format!("The user answered: {a}"),
                                    None if hooks.stop().is_set() => {
                                        return self.out(Status::Stopped, "pill.stopped", steps);
                                    }
                                    None => "The user gave no answer.".to_string(),
                                }
                            }
                            name => match tools::parse_call(name, args) {
                                Err(e) => {
                                    list_may_do = false;
                                    format!("Error: {e}")
                                }
                                // The next turn takes the picture.
                                Ok(Command::Screenshot) => {
                                    list_may_do = false;
                                    "Screenshot attached next.".to_string()
                                }
                                Ok(cmd) => {
                                    list_may_do &= matches!(
                                        cmd,
                                        Command::Click(Target::Name(_) | Target::Number(_))
                                    );
                                    // Later calls of one reply were planned on an older screen: check first.
                                    let checked = if self.cfg.hybrid && !calls.is_empty() {
                                        recheck(cmd, desktop, &controls, &app_before).await
                                    } else {
                                        Some((cmd, None))
                                    };
                                    let Some((cmd, fresh)) = checked else {
                                        off_track = true;
                                        list_may_do = false;
                                        results.push(Message::tool(call.id.clone(), SKIPPED));
                                        calls.push(call);
                                        continue;
                                    };
                                    hooks
                                        .status(&cmd.to_line().unwrap_or_else(|| name.to_string()));
                                    let now = fresh.as_deref().unwrap_or(&controls);
                                    // Waits and looks in between do not reset the count.
                                    if cmd.is_input() || matches!(cmd, Command::Scroll { .. }) {
                                        let key = action_key(&cmd, desktop, now, self.cfg.display);
                                        repeats = if key == last_action { repeats + 1 } else { 1 };
                                        last_action = key;
                                        if repeats == 3 {
                                            count(tokens, usage, estimate, &text, &calls);
                                            return self.out(
                                                Status::StepLimit,
                                                "error.repeat",
                                                steps,
                                            );
                                        }
                                    }
                                    tiers.push(if is_local { "local-model" } else { "cloud" });
                                    let act = self.act(
                                        cmd, desktop, hooks, now, &mut steps, is_local, is_local,
                                    );
                                    match act.await {
                                        None => {
                                            return self.out(
                                                Status::Stopped,
                                                "pill.stopped",
                                                steps,
                                            );
                                        }
                                        Some(Ok(o)) => {
                                            extra_images.extend(o.image);
                                            o.text
                                        }
                                        Some(Err(e)) => {
                                            list_may_do = false;
                                            off_track = self.cfg.hybrid;
                                            format!("Error: {e}")
                                        }
                                    }
                                }
                            },
                        };
                        results.push(Message::tool(call.id.clone(), reply));
                        calls.push(call);
                    }
                }
                if hooks.stop().is_set() {
                    return self.out(Status::Stopped, "pill.stopped", steps);
                }
            }
            count(tokens, usage, estimate, &text, &calls);

            if calls.is_empty() {
                // A plain answer ends the run.
                let text = text.trim().to_string();
                if text.is_empty() {
                    return fail(t(&self.cfg.language, "error.generic"), steps);
                }
                return Outcome {
                    status: Status::Done,
                    text,
                    steps,
                    tokens: Tokens::default(),
                    tiers: Vec::new(),
                };
            }
            let mut assistant = Message::assistant(text);
            assistant.tool_calls = calls;
            msgs.push(assistant);
            msgs.append(&mut results);
        }
        self.out(Status::StepLimit, "error.step_limit", steps)
    }
}

/// A batched step against the screen as it is now. None when the screen is not what the model saw.
async fn recheck(
    cmd: Command,
    d: &dyn Desktop,
    seen: &[Control],
    app: &str,
) -> Option<(Command, Option<Vec<Control>>)> {
    let name = match cmd.target() {
        Some(Target::Name(n)) => n.clone(),
        // Numbers belong to the old list, so follow the control by its name.
        Some(Target::Number(n)) => seen.get((*n as usize).checked_sub(1)?)?.name.clone(),
        Some(Target::Pos(..)) => return (d.controls().ok()? == seen).then_some((cmd, None)),
        None => {
            let typing = matches!(cmd, Command::Type(_) | Command::Press(_));
            return (!typing || d.foreground().map(|w| w.app).unwrap_or_default() == app)
                .then_some((cmd, None));
        }
    };
    let fresh = router::wait_for(d, &name).await?;
    let target = Target::Name(name);
    let cmd = match cmd {
        Command::Click(_) => Command::Click(target),
        Command::DoubleClick(_) => Command::DoubleClick(target),
        Command::RightClick(_) => Command::RightClick(target),
        _ => Command::Point(target),
    };
    Some((cmd, Some(fresh)))
}

/// Add one reply to the run total. Falls back to estimates when the provider sent no count.
fn count(
    total: &mut Tokens,
    usage: Option<(u64, u64)>,
    estimate: u64,
    text: &str,
    calls: &[ToolCall],
) {
    let (input, output) = usage.unwrap_or_else(|| {
        total.estimated = true;
        let chars = text.len()
            + calls
                .iter()
                .map(|c| c.name.len() + c.arguments.to_string().len())
                .sum::<usize>();
        (estimate, chars as u64 / 4)
    });
    total.input += input;
    total.output += output;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::mock::MockDesktop;
    use crate::safety::StopFlag;
    use futures_util::stream::{self, BoxStream};
    use glint_ai::ProviderId;
    use serde_json::json;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    /// A scripted cloud model.
    struct Script(Mutex<VecDeque<Vec<ChatEvent>>>);

    #[async_trait::async_trait]
    impl Provider for Script {
        fn id(&self) -> ProviderId {
            ProviderId::Openai
        }
        async fn chat(&self, _: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
            let evs = self
                .0
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| vec![ChatEvent::Done]);
            Ok(stream::iter(evs).boxed())
        }
    }

    fn call(id: &str, name: &str, arguments: serde_json::Value) -> ChatEvent {
        ChatEvent::ToolCall(ToolCall {
            id: id.into(),
            name: name.into(),
            arguments,
            extra: None,
        })
    }

    struct Hooks {
        stop: StopFlag,
        allow: bool,
        asked: Mutex<Vec<Risk>>,
    }

    #[async_trait::async_trait]
    impl UiHooks for Hooks {
        fn stop(&self) -> &StopFlag {
            &self.stop
        }
        fn status(&self, _: &str) {}
        async fn approve(&self, _: &str, risk: Risk) -> bool {
            self.asked.lock().unwrap().push(risk);
            self.allow
        }
        async fn ask(&self, _: &str) -> Option<String> {
            None
        }
    }

    fn hooks(allow: bool) -> Hooks {
        Hooks {
            stop: StopFlag::default(),
            allow,
            asked: Mutex::new(vec![]),
        }
    }

    #[test]
    fn windows_of_targets() {
        let w = |app: &str, title: &str| WindowInfo {
            app: app.into(),
            title: title.into(),
            ..Default::default()
        };
        let settings = w("ApplicationFrameHost.exe", "Settings");
        assert!(is_window_of("ms-settings:sound", &settings));
        assert!(is_window_of(
            "shell:downloads",
            &w("explorer.exe", "Downloads")
        ));
        assert!(is_window_of("devmgmt.msc", &w("mmc.exe", "Device Manager")));
        assert!(is_window_of("chrome", &w("chrome.exe", "New Tab")));
        assert!(is_window_of("", &w("msedge.exe", "Bing")));
        assert!(!is_window_of("paint", &settings));
    }

    #[tokio::test]
    async fn open_then_type_needs_no_model() {
        let d = MockDesktop::default();
        let out = Agent::new(AgentConfig::default())
            .run(
                "open notepad then type hello",
                &script(vec![]),
                &d,
                &hooks(true),
            )
            .await;
        assert_eq!(out.status, Status::Done);
        assert_eq!(d.calls(), ["open notepad", "type hello"]);
    }

    #[tokio::test]
    async fn chain_asks_per_step_and_stops_on_no_or_stop() {
        let goal = "copy then close window then paste";
        let run = async |h: &Hooks| {
            let d = MockDesktop::default();
            let out = Agent::new(AgentConfig::default())
                .run_with_local(goal, &Script(Default::default()), None, &d, h)
                .await;
            (out.status, d.calls())
        };
        let yes = hooks(true);
        assert_eq!(
            run(&yes).await,
            (
                Status::Done,
                vec![
                    "press ctrl+c".into(),
                    "press alt+f4".into(),
                    "press ctrl+v".into()
                ]
            )
        );
        assert_eq!(*yes.asked.lock().unwrap(), [Risk::Close]);
        // "no" keeps the first step and drops the rest
        let no = hooks(false);
        assert_eq!(
            run(&no).await,
            (Status::Failed, vec!["press ctrl+c".into()])
        );
        let stopped = hooks(true);
        stopped.stop.request();
        assert_eq!(run(&stopped).await, (Status::Stopped, vec![]));
    }

    fn control(id: &str, name: &str) -> Control {
        Control {
            id: id.into(),
            name: name.into(),
            role: "button".into(),
            rect: Rect {
                left: 10,
                top: 10,
                right: 50,
                bottom: 30,
            },
            selected: None,
        }
    }

    fn script(turns: Vec<Vec<ChatEvent>>) -> Script {
        Script(Mutex::new(turns.into()))
    }

    #[tokio::test]
    async fn two_step_run() {
        let provider = script(vec![
            vec![
                call("1", "click", json!({ "target": "Save" })),
                ChatEvent::Done,
            ],
            vec![
                call("2", "done", json!({ "summary": "Saved the file." })),
                ChatEvent::Done,
            ],
        ]);
        let desktop = MockDesktop {
            controls: vec![control("c1", "Save")],
            ..Default::default()
        };
        let h = hooks(true);
        let out = Agent::new(AgentConfig::default())
            .run("save it", &provider, &desktop, &h)
            .await;
        assert_eq!(out.status, Status::Done);
        assert_eq!(out.text, "Saved the file.");
        assert_eq!(out.steps, vec!["click Save".to_string()]);
        assert_eq!(desktop.calls(), vec!["invoke c1".to_string()]);
        assert!(h.asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn declined_action_does_not_run() {
        let provider = script(vec![
            vec![call("1", "click", json!({ "number": 1 })), ChatEvent::Done],
            vec![
                call("2", "done", json!({ "summary": "ok" })),
                ChatEvent::Done,
            ],
        ]);
        let desktop = MockDesktop {
            controls: vec![control("c1", "Delete all files")],
            ..Default::default()
        };
        let h = hooks(false);
        let out = Agent::new(AgentConfig::default())
            .run("clean up", &provider, &desktop, &h)
            .await;
        assert_eq!(*h.asked.lock().unwrap(), vec![Risk::Delete]);
        assert!(desktop.calls().is_empty());
        assert!(out.steps.is_empty());
    }

    /// Keeps each request.
    struct Spy(Script, Mutex<Vec<ChatRequest>>);

    #[async_trait::async_trait]
    impl Provider for Spy {
        fn id(&self) -> ProviderId {
            ProviderId::Openai
        }
        async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
            self.1.lock().unwrap().push(req.clone());
            self.0.chat(req).await
        }
    }

    /// A control list that changes after the first click.
    fn many(prefix: &str) -> Vec<Control> {
        (0..6)
            .map(|i| control(&format!("{prefix}{i}"), &format!("{prefix} {i}")))
            .collect()
    }

    #[test]
    fn lists_short_visible_names_with_stable_numbers() {
        let mut c = vec![
            control("a", ""),
            control("b", &"x".repeat(90)),
            control("c", "Hidden"),
        ];
        c[2].rect = Rect::default();
        let (s, n) = describe(&c);
        assert_eq!(
            (s, n),
            (
                format!("Controls:\n2. {} [button]", "x".repeat(MAX_NAME)),
                1
            )
        );
    }

    #[tokio::test]
    async fn old_screens_are_dropped_and_prefix_is_stable() {
        let spy = Spy(
            script(vec![
                vec![call("1", "wait", json!({ "ms": 100 })), ChatEvent::Done],
                vec![
                    call("2", "done", json!({})),
                    ChatEvent::Usage {
                        input: 7,
                        output: 1,
                    },
                    ChatEvent::Done,
                ],
            ]),
            Mutex::default(),
        );
        let desktop = MockDesktop {
            controls: many("Item"),
            ..Default::default()
        };
        let out = Agent::new(AgentConfig::default())
            .run("do\nit", &spy, &desktop, &hooks(true))
            .await;
        assert!(out.tokens.estimated && out.tokens.input > 0);
        let reqs = spy.1.lock().unwrap();
        assert_eq!(reqs[0].messages[0].text, reqs[1].messages[0].text);
        assert_eq!(json!(reqs[0].tools), json!(reqs[1].tools));
        assert_eq!(reqs[1].messages[1].text, "Goal: do\nit");
        assert!(reqs[1].messages[1].images.is_empty());
        // Waiting is not a click, so the picture comes along.
        assert_eq!(reqs[1].messages.last().unwrap().images.len(), 1);
    }

    #[tokio::test]
    async fn text_only_after_a_click_that_changed_the_list() {
        struct Changing(MockDesktop);
        impl Desktop for Changing {
            fn controls(&self) -> Result<Vec<Control>, String> {
                Ok(many(if self.0.calls().is_empty() {
                    "Old"
                } else {
                    "New"
                }))
            }
            fn screen_rect(&self, m: usize) -> Result<Rect, String> {
                self.0.screen_rect(m)
            }
            fn screenshot(&self, m: usize) -> Result<Vec<u8>, String> {
                self.0.screenshot(m)
            }
            fn crop(&self, r: Rect) -> Result<Vec<u8>, String> {
                self.0.crop(r)
            }
            fn foreground(&self) -> Result<crate::desktop::WindowInfo, String> {
                self.0.foreground()
            }
            fn invoke(&self, id: &str) -> Result<(), String> {
                self.0.invoke(id)
            }
            fn click(&self, x: i32, y: i32, b: Button, d: bool) -> Result<(), String> {
                self.0.click(x, y, b, d)
            }
            fn type_text(&self, t: &str) -> Result<(), String> {
                self.0.type_text(t)
            }
            fn press_key(&self, c: &str) -> Result<(), String> {
                self.0.press_key(c)
            }
            fn scroll(&self, d: crate::desktop::Dir, a: i32) -> Result<(), String> {
                self.0.scroll(d, a)
            }
            fn open_app(&self, n: &str) -> Result<(), String> {
                self.0.open_app(n)
            }
            fn open_url(&self, u: &str) -> Result<(), String> {
                self.0.open_url(u)
            }
            fn user_active_since(&self, ms: u64) -> bool {
                self.0.user_active_since(ms)
            }
            fn show_badges(&self, b: Vec<Badge>) -> Result<(), String> {
                self.0.show_badges(b)
            }
            fn hide_badges(&self) {
                self.0.hide_badges()
            }
            fn point_at(&self, x: i32, y: i32, l: &str) -> Result<(), String> {
                self.0.point_at(x, y, l)
            }
            fn record_screen(&self, s: bool) -> Result<(), String> {
                self.0.record_screen(s)
            }
        }
        let spy = Spy(
            script(vec![
                vec![call("1", "click", json!({ "number": 1 })), ChatEvent::Done],
                vec![call("2", "screenshot", json!({})), ChatEvent::Done],
                vec![call("3", "done", json!({})), ChatEvent::Done],
            ]),
            Mutex::default(),
        );
        Agent::new(AgentConfig::default())
            .run("go", &spy, &Changing(MockDesktop::default()), &hooks(true))
            .await;
        let images: Vec<usize> = spy
            .1
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.messages.last().unwrap().images.len())
            .collect();
        assert_eq!(images, [1, 0, 1]);
    }

    #[tokio::test]
    async fn local_command_skips_the_model() {
        let desktop = MockDesktop::default();
        let out = Agent::new(AgentConfig::default())
            .run("open notepad", &script(vec![]), &desktop, &hooks(true))
            .await;
        assert_eq!((out.status, out.tokens.input), (Status::Done, 0));
        assert_eq!(desktop.calls(), vec!["open notepad".to_string()]);
    }

    #[tokio::test]
    async fn hybrid_clicks_a_named_control_without_a_model() {
        let desktop = MockDesktop {
            controls: vec![control("c1", "Search")],
            ..Default::default()
        };
        let cfg = AgentConfig {
            hybrid: true,
            ..Default::default()
        };
        let out = Agent::new(cfg)
            .run("click Search", &script(vec![]), &desktop, &hooks(true))
            .await;
        assert_eq!(
            (out.status, out.tiers, out.steps),
            (
                Status::Done,
                vec!["ui-match"],
                vec!["click Search".to_string()]
            )
        );
    }

    #[tokio::test]
    async fn hybrid_still_asks_before_a_risky_click() {
        let desktop = MockDesktop {
            controls: vec![control("c1", "Delete")],
            ..Default::default()
        };
        let cfg = AgentConfig {
            hybrid: true,
            ..Default::default()
        };
        let h = hooks(false);
        Agent::new(cfg)
            .run("click Delete", &script(vec![]), &desktop, &h)
            .await;
        assert_eq!(*h.asked.lock().unwrap(), vec![Risk::Delete]);
        assert!(desktop.calls().is_empty());
    }

    #[tokio::test]
    async fn hybrid_skips_the_rest_of_a_batch_after_a_miss() {
        let provider = script(vec![
            vec![
                call("1", "click", json!({ "target": "Save" })),
                call("2", "click", json!({ "target": "Missing" })),
                call("3", "type_text", json!({ "text": "x" })),
                call("4", "done", json!({ "summary": "all fine" })),
                ChatEvent::Done,
            ],
            vec![
                call("5", "done", json!({ "summary": "checked" })),
                ChatEvent::Done,
            ],
        ]);
        let desktop = MockDesktop {
            controls: vec![control("c1", "Save")],
            ..Default::default()
        };
        let cfg = AgentConfig {
            hybrid: true,
            ..Default::default()
        };
        let out = Agent::new(cfg)
            .run("do it", &provider, &desktop, &hooks(true))
            .await;
        assert_eq!(out.text, "checked");
        assert_eq!(desktop.calls(), vec!["invoke c1".to_string()]);
    }

    #[tokio::test]
    async fn built_in_key_and_named_click_need_no_model() {
        let desktop = MockDesktop {
            controls: vec![control("c1", "Search")],
            ..Default::default()
        };
        let cfg = AgentConfig {
            instructions: "Be brief.".into(),
            ..Default::default()
        };
        for goal in ["copy", "klik Search"] {
            let out = Agent::new(cfg.clone())
                .run(goal, &script(vec![]), &desktop, &hooks(true))
                .await;
            assert_eq!((out.status, out.tokens.input), (Status::Done, 0));
        }
        assert_eq!(desktop.calls(), ["press ctrl+c", "invoke c1"]);
    }

    #[tokio::test]
    async fn local_model_picks_only_in_hybrid() {
        // The mock screen never changes, so the pick is rejected and the cloud model is asked.
        for (hybrid, asked) in [(false, 0), (true, 1)] {
            let local = Spy(
                script(vec![vec![
                    call("1", "click", json!({ "number": 1 })),
                    ChatEvent::Done,
                ]]),
                Mutex::default(),
            );
            let desktop = MockDesktop {
                controls: vec![control("c1", "Save")],
                ..Default::default()
            };
            let cfg = AgentConfig {
                hybrid,
                ..Default::default()
            };
            let cloud = script(vec![vec![call("2", "done", json!({})), ChatEvent::Done]]);
            Agent::new(cfg)
                .run_with_local("store it", &cloud, Some(&local), &desktop, &hooks(true))
                .await;
            assert_eq!(local.1.lock().unwrap().len(), asked);
        }
    }

    #[tokio::test]
    async fn stop_and_step_limit() {
        let desktop = MockDesktop::default();
        let h = hooks(true);
        h.stop.request();
        let out = Agent::new(AgentConfig::default())
            .run("x", &script(vec![]), &desktop, &h)
            .await;
        assert_eq!(out.status, Status::Stopped);

        let turns = (0..3)
            .map(|i| {
                vec![
                    call(&i.to_string(), "wait", json!({ "ms": 100 })),
                    ChatEvent::Done,
                ]
            })
            .collect();
        let cfg = AgentConfig {
            max_steps: 2,
            ..Default::default()
        };
        let out = Agent::new(cfg)
            .run("x", &script(turns), &desktop, &hooks(true))
            .await;
        assert_eq!(out.status, Status::StepLimit);
    }

    /// A scripted local model.
    struct Small(Spy);

    #[async_trait::async_trait]
    impl Provider for Small {
        fn id(&self) -> ProviderId {
            ProviderId::Local
        }
        async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
            self.0.chat(req).await
        }
    }

    fn small(turns: Vec<Vec<ChatEvent>>) -> Small {
        Small(Spy(script(turns), Mutex::default()))
    }

    fn clicks(n: usize, args: serde_json::Value) -> Vec<Vec<ChatEvent>> {
        (0..n)
            .map(|i| vec![call(&i.to_string(), "click", args.clone()), ChatEvent::Done])
            .collect()
    }

    fn one(name: &str) -> MockDesktop {
        MockDesktop {
            controls: vec![control("c1", name)],
            ..Default::default()
        }
    }

    /// `open` fails.
    struct NoApps(MockDesktop);
    impl Desktop for NoApps {
        fn open_app(&self, _: &str) -> Result<(), String> {
            Err("No such app.".into())
        }
        fn controls(&self) -> Result<Vec<Control>, String> {
            self.0.controls()
        }
        fn screen_rect(&self, m: usize) -> Result<Rect, String> {
            self.0.screen_rect(m)
        }
        fn screenshot(&self, m: usize) -> Result<Vec<u8>, String> {
            self.0.screenshot(m)
        }
        fn crop(&self, r: Rect) -> Result<Vec<u8>, String> {
            self.0.crop(r)
        }
        fn foreground(&self) -> Result<crate::desktop::WindowInfo, String> {
            self.0.foreground()
        }
        fn invoke(&self, id: &str) -> Result<(), String> {
            self.0.invoke(id)
        }
        fn click(&self, x: i32, y: i32, b: Button, d: bool) -> Result<(), String> {
            self.0.click(x, y, b, d)
        }
        fn type_text(&self, t: &str) -> Result<(), String> {
            self.0.type_text(t)
        }
        fn press_key(&self, c: &str) -> Result<(), String> {
            self.0.press_key(c)
        }
        fn scroll(&self, d: crate::desktop::Dir, a: i32) -> Result<(), String> {
            self.0.scroll(d, a)
        }
        fn open_url(&self, u: &str) -> Result<(), String> {
            self.0.open_url(u)
        }
        fn user_active_since(&self, ms: u64) -> bool {
            self.0.user_active_since(ms)
        }
        fn show_badges(&self, b: Vec<Badge>) -> Result<(), String> {
            self.0.show_badges(b)
        }
        fn hide_badges(&self) {
            self.0.hide_badges()
        }
        fn point_at(&self, x: i32, y: i32, l: &str) -> Result<(), String> {
            self.0.point_at(x, y, l)
        }
        fn record_screen(&self, s: bool) -> Result<(), String> {
            self.0.record_screen(s)
        }
    }

    #[tokio::test]
    async fn failed_local_command_never_reaches_a_local_model() {
        for local_loop in [false, true] {
            let model = small(clicks(1, json!({ "number": 1 })));
            let desktop = NoApps(one("Close Tab"));
            let cfg = AgentConfig {
                local_loop,
                ..Default::default()
            };
            let out = Agent::new(cfg)
                .run("open calculator", &model, &desktop, &hooks(true))
                .await;
            assert_eq!(
                (out.status, out.text.as_str()),
                (Status::Failed, "No such app.")
            );
            assert!(model.0.1.lock().unwrap().is_empty());
            assert!(desktop.0.calls().is_empty());
        }
    }

    /// A custom provider on a local address: not ProviderId::Local, still local.
    struct OnLan(Small);

    #[async_trait::async_trait]
    impl Provider for OnLan {
        fn id(&self) -> ProviderId {
            ProviderId::Custom
        }
        fn is_local(&self) -> bool {
            true
        }
        async fn chat(&self, req: ChatRequest) -> glint_ai::Result<BoxStream<'static, ChatEvent>> {
            self.0.chat(req).await
        }
    }

    #[tokio::test]
    async fn lan_provider_gets_one_pick_and_no_loop() {
        let model = OnLan(small(clicks(5, json!({ "number": 1 }))));
        let out = Agent::new(AgentConfig::default())
            .run("tidy up", &model, &one("Go"), &hooks(true))
            .await;
        assert_eq!(out.text, t("en", "error.need_cloud"));
        assert_eq!(model.0.0.1.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn local_provider_gets_one_safe_pick_and_no_loop() {
        // A safe pick that the screen did not react to, and a risky pick.
        for (name, calls) in [("Go", vec!["invoke c1"]), ("Close Tab", vec![])] {
            let model = small(clicks(5, json!({ "number": 1 })));
            let desktop = one(name);
            let out = Agent::new(AgentConfig::default())
                .run("tidy up", &model, &desktop, &hooks(true))
                .await;
            assert_eq!(out.status, Status::Stopped);
            assert_eq!(out.text, t("en", "error.need_cloud"));
            assert_eq!(model.0.1.lock().unwrap().len(), 1);
            assert_eq!(desktop.calls(), calls);
        }
    }

    #[tokio::test]
    async fn local_loop_asks_every_click_even_when_autonomous() {
        let model = small(clicks(1, json!({ "number": 1 })));
        let desktop = one("Go");
        let cfg = AgentConfig {
            local_loop: true,
            autonomous: true,
            ask_before: AskBefore::Nothing,
            ..Default::default()
        };
        let h = hooks(false);
        Agent::new(cfg).run("tidy up", &model, &desktop, &h).await;
        assert_eq!(h.asked.lock().unwrap().len(), 1);
        assert!(desktop.calls().is_empty());
    }

    #[tokio::test]
    async fn autonomous_local_model_still_asks_before_dont_save() {
        let cfg = AgentConfig {
            autonomous: true,
            ask_before: AskBefore::Nothing,
            ..Default::default()
        };
        let desktop = one("Don't Save");
        let h = hooks(false);
        Agent::new(cfg)
            .run("click Don't Save", &small(vec![]), &desktop, &h)
            .await;
        assert_eq!(*h.asked.lock().unwrap(), vec![Risk::Delete]);
        assert!(desktop.calls().is_empty());
    }

    #[tokio::test]
    async fn third_identical_action_ends_the_task() {
        let cfg = AgentConfig {
            local_loop: true,
            ..Default::default()
        };
        let cloud = script(clicks(5, json!({ "target": "Go" })));
        let local = small(clicks(5, json!({ "number": 1 })));
        for model in [&cloud as &dyn Provider, &local] {
            let desktop = one("Go");
            let out = Agent::new(cfg.clone())
                .run("tidy up", model, &desktop, &hooks(true))
                .await;
            assert_eq!(out.status, Status::StepLimit);
            assert_eq!(out.text, t("en", "error.repeat"));
            assert_eq!(desktop.calls(), ["invoke c1", "invoke c1"]);
        }
    }

    #[tokio::test]
    async fn closing_asks_at_the_default_level() {
        for keys in ["ctrl+w", "ctrl+f4", "alt+f4"] {
            let provider = script(vec![vec![
                call("1", "press_key", json!({ "keys": keys })),
                ChatEvent::Done,
            ]]);
            let desktop = MockDesktop::default();
            let h = hooks(false);
            Agent::new(AgentConfig::default())
                .run("tidy up", &provider, &desktop, &h)
                .await;
            assert_eq!(*h.asked.lock().unwrap(), vec![Risk::Close], "{keys}");
            assert!(desktop.calls().is_empty());
        }
        // Built-in command.
        let desktop = MockDesktop::default();
        let h = hooks(false);
        Agent::new(AgentConfig::default())
            .run("close tab", &script(vec![]), &desktop, &h)
            .await;
        assert_eq!(*h.asked.lock().unwrap(), vec![Risk::Close]);
        assert!(desktop.calls().is_empty());
    }
}
