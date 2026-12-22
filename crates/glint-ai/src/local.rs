//! Local mode: run `llama-server.exe` and talk to it as an OpenAI-compatible server.
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::{Child, Command};

use crate::compat::{CompatParams, OpenAiCompat};
use crate::defaults::{LOCAL_CTX_SIZE, LOCAL_MODEL, LOCAL_READY_TIMEOUT_SECS};
use crate::error::{Error, Result};
use crate::types::{ChatEvent, ChatRequest, Provider, ProviderId};

/// Where the server and model files live. Paths come from settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalConfig {
    pub server_path: PathBuf,
    pub model_path: PathBuf,
    /// Vision projector file for image input.
    pub mmproj_path: Option<PathBuf>,
    #[serde(default = "ctx")]
    pub ctx_size: u32,
    #[serde(default = "ready_secs")]
    pub ready_timeout_secs: u64,
}

fn ctx() -> u32 {
    LOCAL_CTX_SIZE
}
fn ready_secs() -> u64 {
    LOCAL_READY_TIMEOUT_SECS
}

fn health_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

/// llama-server registers `/health` under `--api-prefix`. The bare route is a fallback for builds that skip the prefix.
fn health_urls(root: &str, prefix: &str) -> Vec<String> {
    vec![
        format!("{root}/{prefix}/health"),
        format!("{root}/{prefix}/v1/health"),
        format!("{root}/health"),
    ]
}

/// Ready is HTTP 200. The server answers 503 while the model loads.
async fn healthy(http: &reqwest::Client, urls: &[String]) -> bool {
    for url in urls {
        if let Ok(r) = http.get(url).timeout(Duration::from_secs(2)).send().await
            && r.status().is_success()
        {
            return true;
        }
    }
    false
}

/// Poll a llama-server at `root` (like `http://127.0.0.1:8080`) until `/health` answers 200 or `limit` passes.
pub async fn wait_healthy(root: &str, prefix: &str, limit: Duration) -> Result<()> {
    let http = health_client()?;
    let urls = health_urls(root.trim_end_matches('/'), prefix);
    let deadline = tokio::time::Instant::now() + limit;
    while tokio::time::Instant::now() < deadline {
        if healthy(&http, &urls).await {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(Error::Process(
        "The local model server did not become ready in time.".into(),
    ))
}

/// A running llama-server child. Dropping it kills the process.
pub struct LocalServer {
    child: Child,
    port: u16,
    prefix: String,
}

fn file_name(p: &Path) -> Result<&std::ffi::OsStr> {
    p.file_name()
        .ok_or_else(|| Error::Config("Bad local model path.".into()))
}

/// Random path segment so other local programs cannot guess the API address.
fn random_prefix() -> String {
    use std::hash::{BuildHasher, Hasher};
    let h = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!("{:016x}{:016x}", h(), h())
}

pub(crate) fn server_args(cfg: &LocalConfig, port: u16, prefix: &str) -> Result<Vec<String>> {
    // The server runs in the model folder, so it gets bare file names.
    let name = |p: &Path| file_name(p).map(|n| n.to_string_lossy().into_owned());
    let mut a: Vec<String> = ["--host", "127.0.0.1", "--port"].map(String::from).into();
    a.push(port.to_string());
    a.extend([
        "--api-prefix".into(),
        // Newer builds join the prefix to each route as is, so it needs the slash.
        format!("/{prefix}"),
        "--model".into(),
        name(&cfg.model_path)?,
    ]);
    if let Some(m) = &cfg.mmproj_path {
        a.extend(["--mmproj".into(), name(m)?]);
    }
    a.extend([
        "--ctx-size".into(),
        cfg.ctx_size.to_string(),
        "--parallel".into(),
        "1".into(),
    ]);
    a.extend(["--offline", "--no-webui", "--jinja"].map(String::from));
    Ok(a)
}

impl LocalServer {
    /// Start the server on a free port and wait until it answers.
    pub async fn start(cfg: &LocalConfig) -> Result<Self> {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .map_err(|e| Error::Process(format!("No free local port: {e}")))?
            .port();
        let prefix = random_prefix();
        let dir = cfg
            .model_path
            .parent()
            .ok_or_else(|| Error::Config("Bad local model path.".into()))?;
        let mut cmd = Command::new(&cfg.server_path);
        cmd.args(server_args(cfg, port, &prefix)?)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let child = cmd.spawn().map_err(|_| {
            Error::Process("Could not start the local model server. Check its path.".into())
        })?;
        #[cfg(windows)]
        if let Some(h) = child.raw_handle() {
            // SAFETY: the handle stays open while `child` lives, which covers this call.
            glint_win::job::kill_with_parent(unsafe {
                std::os::windows::io::BorrowedHandle::borrow_raw(h)
            });
        }
        let mut server = Self {
            child,
            port,
            prefix,
        };
        server
            .wait_ready(Duration::from_secs(cfg.ready_timeout_secs))
            .await?;
        Ok(server)
    }

    /// Base URL of the OpenAI-compatible API, ending in `/v1`.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/{}/v1", self.port, self.prefix)
    }

    async fn wait_ready(&mut self, limit: Duration) -> Result<()> {
        let http = health_client()?;
        let urls = health_urls(&format!("http://127.0.0.1:{}", self.port), &self.prefix);
        let deadline = tokio::time::Instant::now() + limit;
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return Err(Error::Process(
                    "The local model server stopped. Check the model files.".into(),
                ));
            }
            if healthy(&http, &urls).await {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Err(Error::Process(
            "The local model server did not become ready in time.".into(),
        ))
    }

    /// The id of the model the server loaded, from `GET /v1/models`.
    pub async fn loaded_model(&self) -> Option<String> {
        let v: Value = health_client()
            .ok()?
            .get(format!("{}/models", self.base_url()))
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        v.pointer("/data/0/id")
            .and_then(Value::as_str)
            .map(String::from)
    }

    /// Stop the server.
    pub async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

/// OpenAI-compatible provider that owns its llama-server process.
pub struct LocalProvider {
    // kill_on_drop ends the child when this provider drops.
    _server: LocalServer,
    inner: OpenAiCompat,
}

impl LocalProvider {
    pub async fn start(cfg: &LocalConfig, model: Option<String>) -> Result<Self> {
        let server = LocalServer::start(cfg).await?;
        let inner = OpenAiCompat::new(CompatParams {
            id: ProviderId::Local,
            label: "The local server".into(),
            base_url: server.base_url(),
            api_version: None,
            model: match model.filter(|m| !m.is_empty()) {
                Some(m) => m,
                None => server
                    .loaded_model()
                    .await
                    .unwrap_or_else(|| LOCAL_MODEL.into()),
            },
            key: None,
            auth_header: None,
            extra_headers: vec![],
            // A small model would spend its reply on thinking.
            extra_body: json!({"temperature": 0, "chat_template_kwargs": {"enable_thinking": false}}),
        })?;
        Ok(Self {
            _server: server,
            inner,
        })
    }
}

#[async_trait::async_trait]
impl Provider for LocalProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Local
    }
    async fn chat(&self, req: ChatRequest) -> Result<BoxStream<'static, ChatEvent>> {
        self.inner.chat(req).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_use_bare_names() {
        let cfg = LocalConfig {
            server_path: "C:/x/llama-server.exe".into(),
            model_path: "C:/models/m.gguf".into(),
            mmproj_path: Some("C:/models/mm.gguf".into()),
            ctx_size: 8192,
            ready_timeout_secs: 5,
        };
        let a = server_args(&cfg, 9000, "abc").unwrap();
        let s = a.join(" ");
        assert!(s.contains("--port 9000 --api-prefix /abc --model m.gguf --mmproj mm.gguf"));
        assert!(s.contains("--ctx-size 8192"));
        assert!(s.contains("--host 127.0.0.1"));
    }
}
