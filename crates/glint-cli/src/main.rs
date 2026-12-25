//! glint-cli: run the Glint agent without the app, plus diagnostics, keys, updates and workflows.
mod bench;
mod desktop_win;
mod doctor;
mod fresh;
mod hard;
mod measure;

use clap::builder::PossibleValuesParser;
use clap::{Parser, Subcommand, ValueEnum};
use desktop_win::WinDesktop;
use glint_ai::{
    CompatParams, LazyProvider, OpenAiCompat, Provider, ProviderConfig, ProviderId,
    ProviderRegistry, resolve_key, save_key,
};
use glint_core::agent::{Agent, AgentConfig, Status};
use glint_core::config::{AskBefore, Config};
use glint_core::errors::GlintError;
use glint_core::safety::{Risk, StopFlag, UiHooks};
use glint_core::workflows::{Store, replay};
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
use std::path::PathBuf;

const EXIT_CODES: &str = "Exit codes:\n  0  success (a run that ended Done)\n  1  error, failed run, or a doctor FAIL\n  2  bad usage, or a setting that only the app may change\n  3  run stopped (Ctrl+C or Stop) or hit the step limit";

#[derive(Parser)]
#[command(name = "glint-cli", version, about = "Run Glint from a terminal", after_help = EXIT_CODES)]
struct Cli {
    /// Print one JSON value on stdout instead of text. Prompts and progress stay on stderr.
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Ask {
    Nothing,
    Costly,
    Sensitive,
    Everything,
}

fn provider_ids() -> PossibleValuesParser {
    PossibleValuesParser::new(ProviderId::ALL.map(ProviderId::as_str))
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the agent on a goal. Approvals are asked on stdin. Ctrl+C stops it.
    Run {
        goal: String,
        #[arg(long, value_parser = provider_ids())]
        provider: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, value_enum)]
        ask_before: Option<Ask>,
        #[arg(long)]
        max_steps: Option<usize>,
        /// Look at the screen, but log clicks and keys instead of sending them.
        #[arg(long)]
        dry_run: bool,
    },
    /// List providers and whether a key is saved. Keys are never shown.
    Providers,
    /// List the models a provider offers.
    Models {
        #[arg(long, value_parser = provider_ids())]
        provider: Option<String>,
    },
    /// Save an API key. The key is read from stdin, never from an argument.
    SetKey {
        #[arg(value_parser = provider_ids())]
        id: String,
    },
    /// Check this PC. Exit code 1 when a check fails.
    Doctor {
        /// Run the update check even if one ran in the last 24 hours.
        #[arg(long)]
        force: bool,
    },
    /// Check for a new release. --install downloads and installs it after a y/n prompt.
    Update {
        #[arg(long)]
        install: bool,
    },
    /// Run the benchmark. Never sends input. Writes CSV and a summary.
    Bench {
        /// Use llama-server and the Qwen model instead of the mock. `local` reads the real screen,
        /// `local-fake` runs the fake desktop. `chatgpt` runs the hard set on a fake PC with the
        /// signed-in ChatGPT account, and uses its quota.
        #[arg(long, value_parser = ["local", "local-fake", "chatgpt"])]
        provider: Option<String>,
        #[arg(long, default_value = "bench/results")]
        out: PathBuf,
        /// Folder with llama-server.exe and the model files.
        #[arg(long, default_value = "vendor/llama")]
        llama_dir: PathBuf,
        /// With `local-fake`: use a server already running on this computer, not llama-server.
        #[arg(long, requires = "model")]
        url: Option<String>,
        /// The model at `--url`, or the ChatGPT model.
        #[arg(long)]
        model: Option<String>,
        /// How often the hard set runs.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=20))]
        rounds: u8,
        /// Give the model at `--url` the full agent loop with screenshots.
        #[arg(long, requires = "url")]
        full: bool,
    },
    /// Time how long one look at the current desktop takes. Sends no input, keeps no picture.
    Measure {
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(u16).range(1..))]
        runs: u16,
    },
    /// Saved workflows.
    Workflow {
        #[command(subcommand)]
        action: Wf,
    },
    /// Read or change settings in config.json.
    Config {
        #[command(subcommand)]
        action: Cfg,
    },
}

#[derive(Subcommand)]
enum Wf {
    List,
    /// Replay a workflow. Asks once first, and again before each delete or close step.
    Run {
        name: String,
        #[arg(long)]
        yes: bool,
        #[arg(long)]
        dry_run: bool,
    },
    Delete {
        name: String,
    },
}

#[derive(Subcommand)]
enum Cfg {
    /// Show one setting, or all of them.
    Get { key: Option<String> },
    /// Change one setting. Autonomous mode can only be changed in the app.
    Set { key: String, value: String },
}

type Res = Result<u8, GlintError>;

fn data_dir() -> Result<PathBuf, String> {
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join("Glint"))
        .ok_or_else(|| "APPDATA is not set.".to_string())
}

fn load_config() -> Result<(PathBuf, Config), String> {
    let path = data_dir()?.join("config.json");
    let cfg = Config::load(&path);
    Ok((path, cfg))
}

fn emit(json: bool, value: Value, text: String) {
    if json {
        println!("{value}")
    } else {
        print!("{text}")
    }
}

/// The error as JSON: the code, the message and the next step.
fn error_json(e: &GlintError, lang: &str) -> Value {
    json!({ "code": e.id(), "error": e.message(lang), "next": e.next(lang) })
}

fn error_text(e: &GlintError, lang: &str) -> String {
    format!("{}\n{}\n{}", e.message(lang), e.next(lang), e.id())
}

fn print_error(json: bool, e: &GlintError) {
    let lang = load_config().map_or_else(|_| "en".into(), |(_, c)| c.language);
    if json {
        println!("{}", error_json(e, &lang));
    }
    eprintln!("error: {}", error_text(e, &lang));
}

fn parse_provider(s: &str) -> Result<ProviderId, String> {
    ProviderId::ALL
        .into_iter()
        .find(|p| p.as_str() == s)
        .ok_or_else(|| format!("Unknown provider: {s}"))
}

fn base_url(cfg: &Config) -> Option<&str> {
    Some(cfg.base_url.trim()).filter(|u| !u.is_empty())
}

/// The vision projector next to the model. Without it llama-server refuses screenshots.
fn find_mmproj(model: &str) -> Option<PathBuf> {
    let dir = std::fs::read_dir(std::path::Path::new(model).parent()?).ok()?;
    dir.flatten().map(|e| e.path()).find(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("mmproj") && n.ends_with(".gguf"))
    })
}

fn provider_cfg(
    cfg: &Config,
    id: ProviderId,
    model: Option<String>,
) -> Result<ProviderConfig, String> {
    let mut v = json!({ "id": id.as_str() });
    if let Some(m) = model.or_else(|| Some(cfg.model.clone()).filter(|m| !m.is_empty())) {
        v["model"] = json!(m);
    }
    if !cfg.speed.is_empty() {
        v["speed"] = json!(cfg.speed);
    }
    if let Some(u) = base_url(cfg).filter(|_| id == ProviderId::Custom) {
        v["base_url"] = json!(u);
    }
    if id == ProviderId::Local {
        let model = doctor::path_or_default(&cfg.llama_model, doctor::LLAMA_MODEL);
        let server = doctor::path_or_default(&cfg.llama_exe, doctor::LLAMA_EXE);
        v["local"] = json!({ "server_path": server, "mmproj_path": find_mmproj(&model), "model_path": model });
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    // One thread: the UI Automation session in WinDesktop lives on the thread that drives the agent.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}

fn stop_on_ctrl_c(stop: &StopFlag) {
    let stop = stop.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            stop.request();
        }
    });
}

fn read_line() -> Option<String> {
    let mut s = String::new();
    std::io::stdin()
        .read_line(&mut s)
        .ok()
        .filter(|n| *n > 0)
        .map(|_| s.trim().to_string())
}

fn prompt(text: &str) -> Option<String> {
    eprint!("{text}");
    let _ = std::io::stderr().flush();
    read_line()
}

fn is_yes(a: Option<String>) -> bool {
    a.is_some_and(|a| matches!(a.to_lowercase().as_str(), "y" | "yes"))
}

struct CliHooks {
    stop: StopFlag,
}

#[async_trait::async_trait]
impl UiHooks for CliHooks {
    fn stop(&self) -> &StopFlag {
        &self.stop
    }
    fn status(&self, text: &str) {
        eprintln!("... {text}");
    }
    async fn approve(&self, question: &str, risk: Risk) -> bool {
        eprintln!("Approval needed ({risk:?}): {question}");
        let q = "Allow? [y/N] ";
        let answer = tokio::task::spawn_blocking(move || prompt(q))
            .await
            .ok()
            .flatten();
        is_yes(answer) && !self.stop.is_set()
    }
    async fn ask(&self, question: &str) -> Option<String> {
        eprintln!("Glint asks: {question}");
        tokio::task::spawn_blocking(|| prompt("> "))
            .await
            .ok()
            .flatten()
            .filter(|a| !a.is_empty())
    }
}

fn run_goal(
    json: bool,
    goal: String,
    provider: Option<String>,
    model: Option<String>,
    ask: Option<Ask>,
    steps: Option<usize>,
    dry: bool,
) -> Res {
    let _ = glint_win::window::set_dpi_aware();
    let (_, cfg) = load_config()?;
    let id = parse_provider(provider.as_deref().unwrap_or(&cfg.provider))?;
    let pcfg = provider_cfg(&cfg, id, model)?;
    let ask_before = match ask {
        Some(Ask::Nothing) => AskBefore::Nothing,
        Some(Ask::Costly) => AskBefore::Costly,
        Some(Ask::Sensitive) => AskBefore::Sensitive,
        Some(Ask::Everything) => AskBefore::Everything,
        None => cfg.ask_before,
    };
    let hybrid = cfg.hybrid_on();
    let small = (hybrid && id != ProviderId::Local)
        .then(|| provider_cfg(&cfg, ProviderId::Local, None))
        .transpose()?
        .map(|mut c| {
            // The configured model name belongs to the main provider.
            c.model = None;
            LazyProvider::new(c)
        });
    let agent = Agent::new(AgentConfig {
        instructions: cfg.instructions.clone(),
        ask_before,
        max_steps: steps.unwrap_or(AgentConfig::default().max_steps),
        display: cfg.display_index,
        language: cfg.language.clone(),
        hybrid,
        local_loop: cfg.local_loop,
        free_commands: cfg.free_commands,
        skip_delete_confirm: cfg.skip_delete_confirm,
        speed: cfg.action_speed,
        ..Default::default()
    });
    let hooks = CliHooks {
        stop: StopFlag::default(),
    };
    let desktop = WinDesktop { dry };
    let rt = runtime()?;
    let outcome = rt.block_on(async {
        // Built on the first request, so a local command needs no key and no server.
        let p = LazyProvider::new(pcfg);
        stop_on_ctrl_c(&hooks.stop);
        let small = small.as_ref().map(|l| l as &dyn Provider);
        Ok::<_, String>(
            agent
                .run_with_local(&goal, &p, small, &desktop, &hooks)
                .await,
        )
    });
    // A stdin read may still wait for Enter. Do not wait for it.
    rt.shutdown_background();
    let o = outcome?;
    let status = format!("{:?}", o.status).to_lowercase();
    let t = o.tokens;
    let about = if t.estimated { "about " } else { "" };
    if !o.tiers.is_empty() {
        eprintln!("steps served by: {}", o.tiers.join(", "));
    }
    eprintln!("tokens: {about}{} in, {about}{} out", t.input, t.output);
    let mut value = json!({ "status": status, "text": o.text, "steps": o.steps,
        "tokens": { "input": t.input, "output": t.output, "estimated": t.estimated } });
    let mut text = o.text;
    if o.status != Status::Done {
        let e = GlintError::from(text);
        value["text"] = json!(e.message(&cfg.language));
        for (k, v) in error_json(&e, &cfg.language)
            .as_object()
            .into_iter()
            .flatten()
        {
            value[k] = v.clone();
        }
        text = error_text(&e, &cfg.language);
    }
    emit(json, value, format!("{status}: {text}\n"));
    Ok(match o.status {
        Status::Done => 0,
        Status::Failed => 1,
        Status::Stopped | Status::StepLimit => 3,
    })
}

fn providers(json: bool) -> Res {
    let (_, cfg) = load_config()?;
    let rows: Vec<(&str, &str)> = ProviderId::ALL
        .into_iter()
        .map(|id| {
            let key = match id {
                ProviderId::Local | ProviderId::Chatgpt => "n/a",
                _ => match resolve_key(id, base_url(&cfg)) {
                    Ok(Some(_)) => "yes",
                    Ok(None) => "no",
                    Err(_) => "error",
                },
            };
            (id.as_str(), key)
        })
        .collect();
    let text = rows
        .iter()
        .map(|(id, k)| format!("{id:<14} key: {k}\n"))
        .collect();
    emit(
        json,
        json!(
            rows.iter()
                .map(|(id, k)| json!({"id": id, "key": k}))
                .collect::<Vec<_>>()
        ),
        text,
    );
    Ok(0)
}

fn models(json: bool, provider: Option<String>) -> Res {
    let (_, cfg) = load_config()?;
    let id = parse_provider(provider.as_deref().unwrap_or(&cfg.provider))?;
    // The configured model belongs to the configured provider only.
    let model = provider
        .is_none()
        .then(|| cfg.model.clone())
        .filter(|m| !m.is_empty());
    let pcfg = provider_cfg(&cfg, id, model)?;
    let rt = runtime()?;
    let list = rt
        .block_on(ProviderRegistry::list_models(&pcfg))
        .map_err(|e| e.to_string())?;
    let text = list
        .iter()
        .map(|m| {
            format!(
                "{}{}{}\n",
                m.id,
                if m.vision { "  vision" } else { "" },
                if m.audio { "  audio" } else { "" }
            )
        })
        .collect();
    emit(
        json,
        json!(
            list.iter()
                .map(|m| json!({"id": m.id, "vision": m.vision, "audio": m.audio}))
                .collect::<Vec<_>>()
        ),
        text,
    );
    Ok(0)
}

fn set_key(id: String) -> Res {
    let id = parse_provider(&id)?;
    if matches!(id, ProviderId::Local | ProviderId::Chatgpt) {
        return Err(format!("{} needs no API key.", id.as_str()).into());
    }
    let key = if std::io::stdin().is_terminal() {
        rpassword::prompt_password("API key (hidden): ").map_err(|e| e.to_string())?
    } else {
        read_line().unwrap_or_default()
    };
    let key = key.trim();
    if key.is_empty() {
        return Err("No key given.".into());
    }
    if let Some(w) = glint_ai::check_key(id, key) {
        return Err(w.message.into());
    }
    let (_, cfg) = load_config()?;
    save_key(id, key, base_url(&cfg)).map_err(|e| e.to_string())?;
    println!("Saved the key for {}.", id.as_str());
    Ok(0)
}

fn doctor_cmd(json: bool, force: bool) -> Res {
    let (path, cfg) = load_config()?;
    let checks = doctor::run(&path, &cfg, force);
    emit(
        json,
        doctor::json(&checks, &cfg.language),
        doctor::table(&checks, &cfg.language),
    );
    Ok(u8::from(doctor::has_fail(&checks)))
}

fn update_cmd(json: bool, install: bool) -> Res {
    let current = glint_update::current_version();
    let Some(rel) = glint_update::check().map_err(|e| e.to_string())? else {
        emit(
            json,
            json!({ "current": current.to_string(), "latest": null }),
            format!("Up to date (v{current}).\n"),
        );
        return Ok(0);
    };
    emit(
        json,
        json!({ "current": current.to_string(), "latest": rel.version.to_string(), "url": rel.page }),
        format!(
            "v{} is available (you have v{current}).\n{}\n",
            rel.version, rel.page
        ),
    );
    if !install {
        eprintln!("Run `glint-cli update --install` to install it.");
        return Ok(0);
    }
    if !is_yes(prompt(&format!(
        "Download and install v{}? [y/N] ",
        rel.version
    ))) {
        eprintln!("Cancelled.");
        return Ok(0);
    }
    let dir = std::env::temp_dir().join("glint-update");
    let mut last = 101;
    let path = glint_update::download(&rel, &dir, &mut |done, total| {
        if let Some(t) = total.filter(|t| *t > 0) {
            let pct = done * 100 / t;
            if pct != last {
                last = pct;
                eprint!("\rDownloading {pct}%");
            }
        }
    })
    .map_err(|e| e.to_string())?;
    eprintln!("\nChecksum OK. Starting the installer.");
    glint_update::install(&path).map_err(|e| e.to_string())?;
    Ok(0)
}

/// Hard tasks that run at once. Each has a Codex process of its own.
const LANES: usize = 10;

fn hard_cmd(json: bool, model: Option<String>, rounds: usize, out: &std::path::Path) -> Res {
    let cfg: ProviderConfig = serde_json::from_value(json!({ "id": "chatgpt", "model": model }))
        .map_err(|e| e.to_string())?;
    let rows = runtime()?.block_on(async {
        let start = (0..LANES).map(|_| ProviderRegistry::build(&cfg));
        let lanes = futures_util::future::try_join_all(start)
            .await
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(hard::run(&lanes, rounds).await)
    })?;
    let text = bench::report("hard-chatgpt", &rows, out)?;
    let passed = rows.iter().filter(|r| r.pass).count();
    let value = json!({ "summary": text.trim(), "passed": passed, "tasks": rows.len() });
    emit(json, value, text);
    Ok(0)
}

fn bench_cmd(
    json: bool,
    provider: Option<String>,
    out: PathBuf,
    llama_dir: PathBuf,
    server: Option<(String, String)>,
    full: bool,
) -> Res {
    let fake = provider.as_deref() == Some("local-fake");
    let rt = runtime()?;
    let (text, value) = rt.block_on(async {
        if let Some((url, model)) = server {
            if !fake || !glint_ai::is_local_url(&url) {
                return Err("--url needs local-fake and an address on this computer.".into());
            }
            let p = OpenAiCompat::new(CompatParams {
                id: if full {
                    ProviderId::Custom
                } else {
                    ProviderId::Local
                },
                label: "The local server".into(),
                base_url: url,
                api_version: None,
                model,
                key: None,
                auth_header: None,
                extra_headers: vec![],
                extra_body: json!({ "temperature": 0, "reasoning_effort": "none" }),
            })
            .map_err(|e| e.to_string())?;
            return bench::run(Some(&p), true, &out).await;
        }
        let p = match provider {
            Some(_) => {
                let _ = glint_win::window::set_dpi_aware();
                let dir = std::path::absolute(&llama_dir).map_err(|e| e.to_string())?;
                let pcfg: ProviderConfig =
                    serde_json::from_value(json!({ "id": "local", "local": {
                    "server_path": dir.join("llama-server.exe"),
                    "model_path": dir.join("Qwen3VL-2B-Instruct-Q4_K_M.gguf"),
                    "mmproj_path": dir.join("mmproj-Qwen3VL-2B-Instruct-F16.gguf"),
                } }))
                    .map_err(|e| e.to_string())?;
                Some(
                    ProviderRegistry::build(&pcfg)
                        .await
                        .map_err(|e| e.to_string())?,
                )
            }
            None => None,
        };
        bench::run(p.as_deref(), fake, &out).await
        // `p` drops here, inside the runtime, which stops llama-server.
    })?;
    emit(json, value, text);
    Ok(0)
}

fn workflow(json: bool, action: Wf) -> Res {
    let (_, cfg) = load_config()?;
    let store = Store::new(&data_dir()?.join("workflows"));
    match action {
        Wf::List => {
            let names = store.list();
            emit(
                json,
                json!(names),
                names.iter().map(|n| format!("{n}\n")).collect(),
            );
            Ok(0)
        }
        Wf::Delete { name } => {
            if store.delete(&name) {
                Ok(0)
            } else {
                Err(format!("No workflow named {name}.").into())
            }
        }
        Wf::Run { name, yes, dry_run } => {
            let w = store
                .load(&name)
                .ok_or_else(|| format!("No workflow named {name}."))?;
            if !yes
                && !is_yes(prompt(&format!(
                    "Replay {} steps of \"{}\" without per-step approval? [y/N] ",
                    w.steps.len(),
                    w.name
                )))
            {
                eprintln!("Cancelled.");
                return Ok(0);
            }
            let _ = glint_win::window::set_dpi_aware();
            let stop = StopFlag::default();
            let desktop = WinDesktop { dry: dry_run };
            let rt = runtime()?;
            let res = rt.block_on(async {
                stop_on_ctrl_c(&stop);
                let hooks = CliHooks { stop: stop.clone() };
                replay(
                    &w,
                    &desktop,
                    cfg.display_index,
                    &hooks,
                    cfg.skip_delete_confirm,
                    &cfg.language,
                )
                .await
            });
            rt.shutdown_background();
            res?;
            emit(
                json,
                json!({ "workflow": w.name, "status": "done" }),
                format!("Workflow {} done.\n", w.name),
            );
            Ok(0)
        }
    }
}

fn config_cmd(json: bool, action: Cfg) -> Res {
    let (path, cfg) = load_config()?;
    let mut all = serde_json::to_value(&cfg).map_err(|e| e.to_string())?;
    let map = all.as_object_mut().ok_or("Bad config.")?;
    match action {
        Cfg::Get { key } => {
            let v = match &key {
                Some(k) => map
                    .get(k)
                    .cloned()
                    .ok_or_else(|| format!("Unknown setting: {k}"))?,
                None => Value::Object(map.clone()),
            };
            let text = match &v {
                Value::String(s) => format!("{s}\n"),
                other => format!(
                    "{}\n",
                    serde_json::to_string_pretty(other).unwrap_or_default()
                ),
            };
            emit(json, v, text);
            Ok(0)
        }
        Cfg::Set { key, value } => {
            if key.eq_ignore_ascii_case("autonomous") {
                print_error(
                    json,
                    &"Autonomous mode cannot be changed from the CLI.".into(),
                );
                return Ok(2);
            }
            let new = match map
                .get(&key)
                .ok_or_else(|| format!("Unknown setting: {key}"))?
            {
                _ if key == "version" => return Err("version is read-only.".into()),
                Value::Bool(_) => json!(
                    value
                        .parse::<bool>()
                        .map_err(|_| "Use true or false.".to_string())?
                ),
                Value::Number(_) => json!(
                    value
                        .parse::<u64>()
                        .map_err(|_| "Use a whole number.".to_string())?
                ),
                Value::String(_) => json!(value),
                _ => return Err(format!("{key} cannot be set from the CLI.").into()),
            };
            map.insert(key.clone(), new);
            let updated: Config =
                serde_json::from_value(all).map_err(|_| format!("Not a valid value for {key}."))?;
            updated.save(&path).map_err(|e| e.to_string())?;
            emit(
                json,
                json!({ "key": key, "value": value }),
                format!("{key} set.\n"),
            );
            Ok(0)
        }
    }
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    let json = cli.json;
    let res = match cli.cmd {
        Cmd::Run {
            goal,
            provider,
            model,
            ask_before,
            max_steps,
            dry_run,
        } => run_goal(json, goal, provider, model, ask_before, max_steps, dry_run),
        Cmd::Providers => providers(json),
        Cmd::Models { provider } => models(json, provider),
        Cmd::SetKey { id } => set_key(id),
        Cmd::Doctor { force } => doctor_cmd(json, force),
        Cmd::Update { install } => update_cmd(json, install),
        Cmd::Bench {
            provider,
            out,
            llama_dir,
            url,
            model,
            rounds,
            full,
        } => match provider.as_deref() {
            Some("chatgpt") => hard_cmd(json, model, rounds.into(), &out),
            _ => bench_cmd(json, provider, out, llama_dir, url.zip(model), full),
        },
        Cmd::Measure { runs } => measure::run(runs.into())
            .map(|(text, value)| {
                emit(json, value, text);
                0
            })
            .map_err(Into::into),
        Cmd::Workflow { action } => workflow(json, action),
        Cmd::Config { action } => config_cmd(json, action),
    };
    desktop_win::release();
    match res {
        Ok(code) => std::process::ExitCode::from(code),
        Err(e) => {
            print_error(json, &e);
            std::process::ExitCode::from(1)
        }
    }
}
