//! Worker thread: runs local commands, workflows and the agent, so the pill never blocks.
use crate::config;
use crate::desktop::AppDesktop;
use crate::live::run_gated;
use crate::strings::{s, sf};
use async_trait::async_trait;
use eframe::egui;
use glint_ai::{LazyProvider, Provider, ProviderConfig, ProviderRegistry};
use glint_core::agent::{Agent, AgentConfig, Outcome, Status, settle};
use glint_core::commands::Command;
use glint_core::config::{AskBefore, Config};
use glint_core::desktop::Desktop;
use glint_core::safety::{Risk, StopFlag, UiHooks};
use glint_core::workflows::{Store, Workflow, WorkflowCmd, replay};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;

/// What the pill receives.
pub enum UiEv {
    Status(String),
    Approve(String, oneshot::Sender<bool>),
    Ask(String, oneshot::Sender<String>),
    Done {
        text: String,
        outcome: Option<Outcome>,
        need_settings: bool,
        /// The job stopped or an error ended it.
        failed: bool,
    },
    /// A timer ran out.
    Alert(String),
}

pub enum Job {
    Agent(String),
    /// One built-in command, or a chain of them.
    Local(Vec<Command>),
    Workflow(WorkflowCmd, Option<Outcome>),
    /// Text for one person in a chat app. No model.
    Message(glint_core::commands::Message),
    /// An instant tool, see `glint_core::cmd_tools`.
    Tool(glint_core::cmd_tools::Tool),
}

/// Questions that wait for an answer, over all runs. Live mode must not click meanwhile.
static OPEN_APPROVALS: AtomicUsize = AtomicUsize::new(0);

/// Counts down also when the waiting future is dropped.
struct Asking;

impl Drop for Asking {
    fn drop(&mut self) {
        OPEN_APPROVALS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Clone)]
pub struct Hooks {
    pub stop: StopFlag,
    tx: Sender<UiEv>,
    ctx: egui::Context,
    /// Answer every question with yes.
    pub yes: bool,
}

impl Hooks {
    pub fn new(tx: Sender<UiEv>, ctx: egui::Context) -> Self {
        Self {
            stop: StopFlag::default(),
            tx,
            ctx,
            yes: false,
        }
    }

    pub(crate) fn send(&self, ev: UiEv) {
        let _ = self.tx.send(ev);
        self.ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

#[async_trait]
impl UiHooks for Hooks {
    fn stop(&self) -> &StopFlag {
        &self.stop
    }
    fn status(&self, text: &str) {
        self.send(UiEv::Status(text.to_string()));
    }
    fn approval_open(&self) -> bool {
        OPEN_APPROVALS.load(Ordering::SeqCst) > 0
    }
    // The pill drops the sender on Stop, which answers no.
    async fn approve(&self, question: &str, _: Risk) -> bool {
        if self.stop.is_set() {
            return false;
        }
        if self.yes {
            return true;
        }
        let (tx, rx) = oneshot::channel();
        OPEN_APPROVALS.fetch_add(1, Ordering::SeqCst);
        let _asking = Asking;
        self.send(UiEv::Approve(question.to_string(), tx));
        rx.await.unwrap_or(false) && !self.stop.is_set()
    }
    async fn ask(&self, question: &str) -> Option<String> {
        if self.stop.is_set() {
            return None;
        }
        let (tx, rx) = oneshot::channel();
        self.send(UiEv::Ask(question.to_string(), tx));
        rx.await.ok().filter(|a| !a.is_empty())
    }
}

enum Msg {
    Run(Job, Box<Config>, Hooks),
    /// Settings changed: stop a local model that is not needed any more.
    Trim(Box<Config>),
    /// The text box is open: a task will probably follow.
    Warm(Box<Config>),
    Quit,
}

pub struct Runner {
    tx: Sender<Msg>,
    done: Mutex<Receiver<()>>,
}

impl Runner {
    pub fn start(desktop: Arc<AppDesktop>) -> Self {
        let (tx, rx) = channel();
        let (done_tx, done) = channel();
        std::thread::spawn(move || {
            work(rx, desktop);
            let _ = done_tx.send(());
        });
        Self {
            tx,
            done: Mutex::new(done),
        }
    }

    pub fn run(&self, job: Job, cfg: Config, hooks: Hooks) {
        let _ = self.tx.send(Msg::Run(job, Box::new(cfg), hooks));
    }

    pub fn trim(&self, cfg: Config) {
        let _ = self.tx.send(Msg::Trim(Box::new(cfg)));
    }

    pub fn warm(&self, cfg: Config) {
        let _ = self.tx.send(Msg::Warm(Box::new(cfg)));
    }

    /// Drop the provider (which stops llama-server). Set the stop flag of a running job first.
    pub fn quit(&self) {
        let _ = self.tx.send(Msg::Quit);
        let _ = self
            .done
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recv_timeout(Duration::from_secs(5));
    }
}

/// Shared with the task that opens its connection early.
pub(crate) type Cached = Option<(String, Arc<dyn Provider>)>;
/// The small model of the hybrid router, kept loaded between jobs.
type Local = Option<(String, LazyProvider)>;

fn work(rx: Receiver<Msg>, desktop: Arc<AppDesktop>) {
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        // the one thread keeps a connection alive while this one waits for a job
        .worker_threads(1)
        .enable_all()
        .build()
    else {
        return;
    };
    // Kept between jobs: a local llama-server stays loaded until quit or a settings change.
    let mut provider: Cached = None;
    let mut local: Local = None;
    while let Ok(msg) = rx.recv() {
        let (job, cfg, hooks) = match msg {
            Msg::Run(job, cfg, hooks) => (job, cfg, hooks),
            Msg::Trim(cfg) => {
                // the server process is a child of the runtime
                let _guard = rt.enter();
                trim(&cfg, &mut provider, &mut local);
                continue;
            }
            Msg::Warm(cfg) => {
                let work = std::panic::AssertUnwindSafe(|| rt.block_on(warm(&cfg, &mut provider)));
                if std::panic::catch_unwind(work).is_err() {
                    let _guard = rt.enter();
                    provider = None;
                }
                continue;
            }
            Msg::Quit => break,
        };
        let work = async {
            trim(&cfg, &mut provider, &mut local);
            run(job, &cfg, &hooks, &desktop, &mut provider, &mut local).await
        };
        let done = match finish(&rt, &hooks.stop, &cfg.language, work) {
            Some(done) => done,
            None => {
                crate::actionlog::note("ended", "panic, see crash.log");
                // the panic may have left them half changed
                let _guard = rt.enter();
                (provider, local) = (None, None);
                ended(s(&cfg.language, "error.generic"), true)
            }
        };
        hooks.send(done);
    }
    // the provider owns child processes; drop it inside the runtime
    let _guard = rt.enter();
    drop((provider, local));
}

/// Run one job until it ends or the user stops it. None when it panicked.
fn finish(
    rt: &tokio::runtime::Runtime,
    stop: &StopFlag,
    lang: &str,
    job: impl Future<Output = UiEv>,
) -> Option<UiEv> {
    // a blocking child process holds this thread, so `stopped` below cannot run meanwhile
    let flag = stop.clone();
    glint_win::ps::set_stop(Some(Box::new(move || flag.is_set())));
    let text = || ended(s(lang, "pill.stopped"), true);
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rt.block_on(async {
            tokio::select! {
                d = job => d,
                _ = stopped(stop) => text(),
            }
        })
    }))
    .ok();
    glint_win::ps::set_stop(None);
    match done {
        // a child process that Stop killed comes back as an error of the job
        Some(UiEv::Done {
            failed: true,
            outcome: None,
            ..
        }) if stop.is_set() => Some(text()),
        done => done,
    }
}

/// A cloud provider without hybrid keeps no llama-server running.
fn trim(cfg: &Config, provider: &mut Cached, local: &mut Local) {
    if cfg.provider == "local" {
        *local = None;
        return;
    }
    if !cfg.hybrid_on() {
        *local = None;
    }
    if provider
        .as_ref()
        .is_some_and(|(_, p)| p.id() == glint_ai::ProviderId::Local)
    {
        *provider = None;
    }
}

async fn stopped(stop: &StopFlag) {
    while !stop.is_set() {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn done(text: impl Into<String>) -> UiEv {
    ended(text, false)
}

fn ended(text: impl Into<String>, failed: bool) -> UiEv {
    UiEv::Done {
        failed,
        text: text.into(),
        outcome: None,
        need_settings: false,
    }
}

pub(crate) fn ask_level(cfg: &Config) -> AskBefore {
    if cfg.autonomous {
        AskBefore::Nothing
    } else {
        cfg.ask_before
    }
}

async fn run(
    job: Job,
    cfg: &Config,
    hooks: &Hooks,
    desktop: &AppDesktop,
    provider: &mut Cached,
    local: &mut Local,
) -> UiEv {
    let ended_with = match job {
        Job::Local(cmds) => match local_commands(&cmds, cfg, hooks, desktop).await {
            Ok(text) => done(text),
            Err(e) => ended(e, true),
        },
        Job::Message(m) => {
            let agent = Agent::new(AgentConfig {
                ask_before: ask_level(cfg),
                display: cfg.display_index,
                language: cfg.language.clone(),
                autonomous: cfg.autonomous,
                skip_delete_confirm: cfg.skip_delete_confirm,
                ..Default::default()
            });
            let out = agent.send_message(&m, desktop, hooks).await;
            ended(out.text, out.status != Status::Done)
        }
        Job::Tool(tool) => match crate::tools::job(tool, cfg, hooks, desktop, provider).await {
            Ok(text) => done(text),
            Err(e) => ended(e, true),
        },
        Job::Workflow(wf, last) => done(workflow(wf, last, cfg, hooks, desktop).await),
        Job::Agent(goal) => agent(goal, cfg, hooks, desktop, provider, local).await,
    };
    if let UiEv::Done { failed, text, .. } = &ended_with {
        // a good reply can hold clipboard or file text, so only an error is written out
        crate::actionlog::note("ended", if *failed { text } else { "ok" });
    }
    ended_with
}

/// Run built-in commands in order, each with its own approval. The first failure ends the chain.
pub(crate) async fn local_commands(
    cmds: &[Command],
    cfg: &Config,
    hooks: &Hooks,
    desktop: &dyn Desktop,
) -> Result<String, String> {
    let mut text = String::new();
    for (i, cmd) in cmds.iter().enumerate() {
        let before = desktop.foreground().ok();
        let out = run_gated(
            cmd,
            desktop,
            hooks,
            ask_level(cfg),
            cfg.display_index,
            &cfg.language,
            cfg.skip_delete_confirm,
            cfg.autonomous,
            false,
        )
        .await;
        text = match out {
            Ok(o) => match o.image {
                Some(jpeg) => match save_shot(&jpeg) {
                    Ok(path) => sf(&cfg.language, "shot", &[("path", &path)]),
                    Err(e) => return Err(e),
                },
                None => o.text,
            },
            Err(e) => return Err(e),
        };
        if i + 1 < cmds.len()
            && let Err(e) = settle(cmd, desktop, before, hooks.stop()).await
        {
            return Err(e);
        }
    }
    Ok(text)
}

fn save_shot(jpeg: &[u8]) -> Result<String, String> {
    let dir = config::data_dir().join("screenshots");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let path = dir.join(format!("glint-{secs}.jpg"));
    std::fs::write(&path, jpeg).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

async fn workflow(
    cmd: WorkflowCmd,
    last: Option<Outcome>,
    cfg: &Config,
    hooks: &Hooks,
    desktop: &dyn Desktop,
) -> String {
    let lang = cfg.language.as_str();
    let store = Store::new(&config::data_dir().join("workflows"));
    match cmd {
        WorkflowCmd::Save(name) => match last.and_then(|o| Workflow::from_outcome(&name, &o)) {
            Some(w) => store.save(&w).map_or_else(
                |e| e.to_string(),
                |_| sf(lang, "saved_wf", &[("name", &w.name)]),
            ),
            None => s(lang, "wf_none"),
        },
        WorkflowCmd::List => {
            let names = store.list();
            if names.is_empty() {
                s(lang, "wf_empty")
            } else {
                sf(lang, "wf_list", &[("names", &names.join(", "))])
            }
        }
        WorkflowCmd::Delete(name) => sf(
            lang,
            if store.delete(&name) {
                "wf_deleted"
            } else {
                "wf_missing"
            },
            &[("name", &name)],
        ),
        WorkflowCmd::Next(name, item) => {
            let Some(w) = store.load(&name) else {
                return sf(lang, "wf_missing", &[("name", &name)]);
            };
            let tries = glint_core::teach::TRIES;
            match glint_core::teach::replay(&w.taught, item, desktop, hooks, lang, tries).await {
                Ok(()) => s(lang, "wf_done"),
                Err(e) => e,
            }
        }
        WorkflowCmd::Run(name) => {
            let Some(w) = store.load(&name) else {
                return sf(lang, "wf_missing", &[("name", &name)]);
            };
            // replay skips the per-step approvals, so ask once
            let q = sf(
                lang,
                "wf_q",
                &[("name", &w.name), ("n", &w.steps.len().to_string())],
            );
            if !cfg.autonomous && !hooks.approve(&q, Risk::Run).await {
                return s(lang, "error.declined");
            }
            match replay(
                &w,
                desktop,
                cfg.display_index,
                hooks,
                cfg.skip_delete_confirm,
                lang,
            )
            .await
            {
                Ok(()) => s(lang, "wf_done"),
                Err(e) => e,
            }
        }
    }
}

pub(crate) fn provider_config(cfg: &Config) -> Result<ProviderConfig, String> {
    let id = crate::settings::provider_id(&cfg.provider)
        .ok_or_else(|| s(&cfg.language, "no_provider"))?;
    // tasks, tools and the early connection all come through here
    if !config::may_send(cfg) {
        let name = config::service_name(cfg);
        return Err(sf(&cfg.language, "ok.need", &[("name", &name)]));
    }
    let opt = |v: &str| (!v.trim().is_empty()).then(|| v.trim().to_string());
    let local = if id == glint_ai::ProviderId::Local {
        Some(serde_json::from_value(config::local_json(cfg)?).map_err(|e| e.to_string())?)
    } else {
        None
    };
    Ok(ProviderConfig {
        id,
        model: opt(&cfg.model),
        // The address belongs to the custom provider. No other key may go there.
        base_url: opt(&cfg.base_url).filter(|_| id == glint_ai::ProviderId::Custom),
        api_version: None,
        auth_header: None,
        extra_headers: vec![],
        extra_body: None,
        local,
        codex_path: None,
        speed: opt(&cfg.speed),
    })
}

/// Build the provider unless the last job left the same one.
pub(crate) async fn connect(cfg: &ProviderConfig, provider: &mut Cached) -> glint_ai::Result<()> {
    let key = serde_json::to_string(cfg).unwrap_or_default();
    if provider.as_ref().is_none_or(|(k, _)| *k != key) {
        *provider = None;
        *provider = Some((key, ProviderRegistry::build(cfg).await?.into()));
    }
    Ok(())
}

fn agent_for(cfg: &Config) -> Agent {
    Agent::new(AgentConfig {
        ask_before: ask_level(cfg),
        display: cfg.display_index,
        language: cfg.language.clone(),
        autonomous: cfg.autonomous,
        secret_names: crate::vault::list(),
        secret_question: s(&cfg.language, "secret_q"),
        instructions: cfg.instructions.clone(),
        hybrid: cfg.hybrid_on(),
        local_loop: cfg.local_loop,
        free_commands: cfg.free_commands,
        skip_delete_confirm: cfg.skip_delete_confirm,
        ..Default::default()
    })
}

/// Open the connection to a cloud model. A failure is silent: the task reports it.
async fn warm(cfg: &Config, provider: &mut Cached) {
    let Ok(pcfg) = provider_config(cfg) else {
        return;
    };
    if pcfg.id == glint_ai::ProviderId::Local || connect(&pcfg, provider).await.is_err() {
        return;
    }
    if let Some((_, p)) = provider {
        let (agent, p) = (agent_for(cfg), p.clone());
        // a task that starts meanwhile does not wait for this
        tokio::spawn(async move { agent.warm(p.as_ref()).await });
    }
}

async fn agent(
    goal: String,
    cfg: &Config,
    hooks: &Hooks,
    desktop: &AppDesktop,
    provider: &mut Cached,
    local: &mut Local,
) -> UiEv {
    let lang = cfg.language.as_str();
    let failed = |text: String| UiEv::Done {
        text,
        outcome: None,
        need_settings: true,
        failed: true,
    };
    let pcfg = match provider_config(cfg) {
        Ok(p) => p,
        Err(e) => return failed(e),
    };
    hooks.status(&s(lang, "pill.thinking"));
    match connect(&pcfg, provider).await {
        Ok(()) => {}
        Err(glint_ai::Error::MissingKey(_)) => return failed(s(lang, "add_key")),
        Err(e) => return failed(e.to_string()),
    }
    let Some((_, p)) = provider.as_ref() else {
        return failed(s(lang, "error.generic"));
    };
    let hybrid = cfg.hybrid_on();
    let lcfg = config::local_json(cfg)
        .ok()
        .filter(|_| hybrid && pcfg.id != glint_ai::ProviderId::Local)
        .and_then(|m| {
            serde_json::from_value::<ProviderConfig>(
                serde_json::json!({ "id": "local", "local": m }),
            )
            .ok()
        });
    let lkey = serde_json::to_string(&lcfg).unwrap_or_default();
    if local.as_ref().is_none_or(|(k, _)| *k != lkey) {
        *local = lcfg.map(|c| (lkey, LazyProvider::new(c)));
    }
    let agent = agent_for(cfg);
    let small = local.as_ref().map(|(_, l)| l as &dyn Provider);
    let out = agent
        .run_with_local(&goal, p.as_ref(), small, desktop, hooks)
        .await;
    for (i, turn) in p.take_turns().iter().enumerate() {
        desktop.timing(&format!("model turn={} {turn}", i + 1));
    }
    let used = format!("{}{}", cfg.provider, if hybrid { "+local" } else { "" });
    desktop.log_tokens(out.tokens, &out.tiers, &used);
    let text = out.text.clone();
    if out.status == Status::Failed {
        // a broken connection or dead local server: build the provider again next time
        *provider = None;
    }
    UiEv::Done {
        text,
        failed: out.status != Status::Done,
        outcome: Some(out),
        need_settings: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn a_panic_or_a_stopped_child_leaves_the_runner_ready() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let text = |ev: Option<UiEv>| match ev {
            Some(UiEv::Done { text, failed, .. }) => Some((text, failed)),
            _ => None,
        };
        let stop = StopFlag::default();
        let bad = finish(&rt, &stop, "en", async { panic!("test panic") });
        assert!(bad.is_none());
        let good = || finish(&rt, &stop, "en", async { done("fine") });
        assert_eq!(text(good()), Some(("fine".into(), false)));

        let flag = stop.clone();
        let user = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            flag.request();
            std::time::Instant::now()
        });
        let blocked = finish(&rt, &stop, "en", async {
            match glint_win::ps::run("Start-Sleep 30") {
                Ok(t) => done(t),
                Err(e) => ended(e.message(), true),
            }
        });
        let took = user.join().unwrap().elapsed();
        assert!(took < Duration::from_millis(500), "{took:?}");
        assert_eq!(text(blocked), Some(("Stopped".into(), true)));
        stop.clear();
        assert_eq!(text(good()), Some(("fine".into(), false)));
    }

    #[test]
    fn nothing_connects_without_consent() {
        let mut cfg = Config::default();
        assert!(provider_config(&cfg).is_err());
        let mut provider: Cached = None;
        block(warm(&cfg, &mut provider));
        assert!(provider.is_none());
        cfg.consent.push("openai".into());
        assert!(provider_config(&cfg).is_ok());
    }

    #[test]
    fn stop_and_dropped_questions_answer_no() {
        let (tx, rx) = channel();
        let hooks = Hooks::new(tx, egui::Context::default());
        // the pill drops the sender: Stop, Esc twice or a closed pill
        let ui = std::thread::spawn(move || drop(rx.recv()));
        assert!(!block(hooks.approve("delete?", Risk::Delete)));
        ui.join().unwrap();
        hooks.stop.request();
        assert!(!block(hooks.approve("delete?", Risk::Delete)));
        assert_eq!(block(hooks.ask("why?")), None);
    }
}
