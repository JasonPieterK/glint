//! Prove that a key and model work before they replace a working connection.
use std::time::Duration;

use serde_json::{Value, json};

use crate::compat::{chat_url, with_auth};
use crate::defaults::defaults;
use crate::error::{Error, Result};
use crate::models::http;
use crate::registry::{ProviderConfig, ProviderRegistry};
use crate::types::ProviderId;
use crate::url_check::normalize_base_url;

/// Red on the left, blue on the right. Only a model that sees can say so.
const TEST_PICTURE: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAAAgCAIAAAAt/+nTAAAAO0lEQVR42u3PMQ0AAAgDMKRMCv5VIAUNHHxNaqA1yav0vCoBAQEBAQEBAQEBAQEBAQEBAQEBAQEBgasFzfqAiJsnL68AAAAASUVORK5CYII=";

/// The model test on a custom server can load gigabytes of weights first.
const LOOK_TIMEOUT: Duration = Duration::from_secs(60);

fn fail(msg: String) -> Error {
    Error::Http(msg)
}

fn refusal(label: &str, status: u16, google: bool) -> Error {
    let text = match status {
        401 | 403 => format!("{label} rejected the key. Paste the full key, then retry."),
        400 if google => {
            format!("{label} rejected the key. Paste the full key, then retry.")
        }
        404 => "The key has no access to this model. Pick a different model.".into(),
        402 | 429 => {
            format!("{label} knows the key, but the account has no credit left or hit a limit.")
        }
        500.. => format!("{label} has a server problem. Retry in a moment."),
        _ => format!("{label} refused the request. Make sure the account has access, then retry."),
    };
    Error::Status(status, text)
}

/// Send one cheap request. `Ok` means the service accepts the key (and, for a
/// custom server, that the model can see pictures). Local mode is tested by starting it.
pub async fn test_connection(cfg: &ProviderConfig, key: Option<String>) -> Result<()> {
    let id = cfg.id;
    let d = defaults(id);
    if id == ProviderId::Local {
        return Err(Error::Config("Start the local server to test it.".into()));
    }
    if id == ProviderId::Chatgpt {
        let list = ProviderRegistry::list_models(cfg).await?;
        return match &cfg.model {
            Some(m) if !list.iter().any(|x| &x.id == m) => Err(Error::Config(
                "Open Settings and pick a ChatGPT model that reads images.".into(),
            )),
            _ => Ok(()),
        };
    }
    let root = normalize_base_url(cfg.base_url.as_deref().unwrap_or(d.base_url))?;
    let model = cfg.model.as_deref().unwrap_or(d.model);
    if model.is_empty() {
        return Err(Error::Config("No model is set. Pick one.".into()));
    }
    let key = key.filter(|k| !k.is_empty());
    if id == ProviderId::Custom {
        return look(cfg, &root, model, key).await;
    }
    let key = key.ok_or(Error::MissingKey(id))?;
    let google = id == ProviderId::Gemini;
    let auth = if google {
        vec![("x-goog-api-key".to_string(), key)]
    } else {
        with_auth(vec![], Some(key), None)
    };
    let client = http()?;
    let mut rb = match id {
        ProviderId::Openai | ProviderId::Gemini => {
            // A model id is one path segment.
            let model: String = url::form_urlencoded::byte_serialize(model.as_bytes()).collect();
            client.get(format!("{root}/models/{model}"))
        }
        ProviderId::Openrouter => client.get(format!("{root}/key")),
        ProviderId::Vercel => client.get(format!("{root}/credits")),
        ProviderId::Deepseek => client.get(format!("{root}/models")),
        // TrustedRouter lists its models to anyone, so only a real request can tell.
        _ => client
            .post(format!("{root}/chat/completions"))
            .json(&json!({"model": model, "max_tokens": 1,
                "messages": [{"role": "user", "content": "Hi"}]})),
    };
    for (k, v) in &auth {
        rb = rb.header(k, v);
    }
    let resp = rb.send().await.map_err(|_| {
        fail(format!(
            "No route to {}. Make sure you are online, then retry.",
            d.label
        ))
    })?;
    let status = resp.status().as_u16();
    if resp.status().is_success() {
        return Ok(());
    }
    // A Google 400 can also mean the service is not available here.
    if google
        && status == 400
        && resp
            .text()
            .await
            .is_ok_and(|t| t.contains("location is not supported"))
    {
        return Err(fail(
            "Google does not offer this service where you are.".into(),
        ));
    }
    Err(refusal(d.label, status, google))
}

/// Ask a custom server to name the colors in the test picture.
async fn look(cfg: &ProviderConfig, root: &str, model: &str, key: Option<String>) -> Result<()> {
    let url = chat_url(root, cfg.api_version.as_deref());
    let headers = with_auth(cfg.extra_headers.clone(), key, cfg.auth_header.clone());
    let client = http()?;
    let ask = |limit: Option<u32>| {
        let mut body = json!({"model": model, "messages": [{"role": "user", "content": [
            {"type": "text", "text": "The image is split into a left half and a right half. Reply with the left color and then the right color, nothing else."},
            {"type": "image_url", "image_url": {"url": TEST_PICTURE}}]}]});
        if let Some(n) = limit {
            body["max_tokens"] = json!(n);
        }
        let mut rb = client.post(&url).timeout(LOOK_TIMEOUT).json(&body);
        for (k, v) in &headers {
            rb = rb.header(k, v);
        }
        async move {
            let resp = rb
                .send()
                .await
                .map_err(|_| fail("The server at this address did not reply.".into()))?;
            let status = resp.status().as_u16();
            match status {
                200..=299 => resp
                    .json::<Value>()
                    .await
                    .map(|v| (status, v))
                    .map_err(|_| fail("The model didn't give a usable answer.".into())),
                401 | 403 => Err(fail(
                    "This server needs a key, or didn't accept the one you entered.".into(),
                )),
                _ => Ok((status, Value::Null)),
            }
        }
    };
    let (mut status, mut reply) = ask(Some(300)).await?;
    // Newer OpenAI and Azure models refuse this way of limiting a reply.
    if status == 400 {
        (status, reply) = ask(None).await?;
    } else if reply.pointer("/choices/0/finish_reason") == Some(&json!("length")) {
        // A model that thinks before it answers may need more room.
        (status, reply) = ask(Some(4000)).await?;
    }
    if !(200..300).contains(&status) {
        return Err(fail(format!(
            "The server rejected \"{model}\". Is the model name correct?"
        )));
    }
    let text = reply
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let sees = text.find("red").is_some_and(|i| text[i..].contains("blue"));
    if sees {
        Ok(())
    } else {
        Err(fail(format!(
            "\"{model}\" can't see pictures, so it can't help on screen."
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Serve one canned reply per connection. Returns the root URL and the requests seen.
    fn server(replies: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let root = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            replies
                .into_iter()
                .map(|(status, body)| {
                    let (mut s, _) = listener.accept().unwrap();
                    let mut req = Vec::new();
                    let mut buf = [0; 4096];
                    loop {
                        let n = s.read(&mut buf).unwrap();
                        req.extend_from_slice(&buf[..n]);
                        let text = String::from_utf8_lossy(&req).to_lowercase();
                        let Some(end) = text.find("\r\n\r\n") else {
                            continue;
                        };
                        let len: usize = text
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .map_or(0, |v| v.parse().unwrap());
                        if n == 0 || req.len() >= end + 4 + len {
                            break;
                        }
                    }
                    write!(
                        s,
                        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                    String::from_utf8_lossy(&req).into_owned()
                })
                .collect()
        });
        (root, seen)
    }

    fn cfg(id: &str, root: &str) -> ProviderConfig {
        serde_json::from_value(json!({"id": id, "base_url": root, "model": "m"})).unwrap()
    }

    async fn run(id: &str, replies: Vec<(u16, &'static str)>) -> (Result<()>, Vec<String>) {
        let (root, seen) = server(replies);
        let out = test_connection(&cfg(id, &root), Some("k".into())).await;
        (out, seen.join().unwrap())
    }

    #[tokio::test]
    async fn each_provider_checks_its_own_endpoint() {
        for (id, line) in [
            ("openai", "GET /v1/models/m "),
            ("gemini", "GET /v1/models/m "),
            ("openrouter", "GET /v1/key "),
            ("vercel", "GET /v1/credits "),
            ("deepseek", "GET /v1/models "),
            ("trustedrouter", "POST /v1/chat/completions "),
        ] {
            let (out, seen) = run(id, vec![(200, "{}")]).await;
            assert!(out.is_ok(), "{id}");
            assert!(seen[0].starts_with(line), "{id}: {}", seen[0]);
        }
    }

    #[tokio::test]
    async fn refusals_say_why() {
        let (out, _) = run("openrouter", vec![(401, "{}")]).await;
        assert!(out.unwrap_err().to_string().contains("rejected the key"));
        let (out, _) = run("deepseek", vec![(402, "{}")]).await;
        assert!(out.unwrap_err().to_string().contains("no credit left"));
        let body = r#"{"error":{"message":"User location is not supported"}}"#;
        let (out, _) = run("gemini", vec![(400, body)]).await;
        assert!(out.unwrap_err().to_string().contains("where you are"));
    }

    #[tokio::test]
    async fn custom_model_must_see_and_retries_without_limit() {
        let seeing = r#"{"choices":[{"message":{"content":"Red, blue"}}]}"#;
        let (out, seen) = run("custom", vec![(400, "{}"), (200, seeing)]).await;
        assert!(out.is_ok());
        assert!(seen[0].contains("max_tokens") && !seen[1].contains("max_tokens"));
        let blind = r#"{"choices":[{"message":{"content":"I cannot see"}}]}"#;
        let (out, _) = run("custom", vec![(200, blind)]).await;
        assert!(out.unwrap_err().to_string().contains("can't see"));
    }
}
