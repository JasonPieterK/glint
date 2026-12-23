//! Codex provider against a fake app-server process (examples/fake_codex.rs).
use std::path::PathBuf;
use std::time::Duration;

use futures_util::StreamExt;
use glint_ai::*;

/// `cargo test` builds examples under the profile dir. Its depth above the test binary differs between Cargo versions.
fn fake() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let name = format!("fake_codex{}", std::env::consts::EXE_SUFFIX);
    exe.ancestors()
        .map(|d| d.join("examples").join(&name))
        .find(|p| p.is_file())
        .expect("run `cargo test` so the fake_codex example is built")
}

async fn drain(mut s: futures_util::stream::BoxStream<'static, ChatEvent>) -> Vec<ChatEvent> {
    let mut out = vec![];
    while let Some(e) = tokio::time::timeout(Duration::from_secs(10), s.next())
        .await
        .expect("stalled")
    {
        out.push(e);
    }
    out
}

#[tokio::test]
async fn sign_in_models_tool_round_trip_and_tiers() {
    let path = fake();
    let server = CodexServer::spawn(Some(&path)).await.unwrap();
    assert!(server.signed_in().await.unwrap());
    let models = server.models().await.unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(
        models[0]
            .tiers
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["priority"]
    );
    let login = server.start_sign_in().await.unwrap();
    assert_eq!(login.login_id, "L1");
    drop(server);

    let p = CodexProvider::start(Some(&path), None)
        .await
        .unwrap()
        .with_speed(Some("priority"));
    assert!(p.hears_audio());
    let req = ChatRequest {
        messages: vec![
            Message::system("s"),
            Message::user("go")
                .with_image(vec![1])
                .with_audio_wav(vec![2, 3]),
        ],
        tools: vec![Tool {
            name: "desktop".into(),
            description: "d".into(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        schema: None,
    };
    let first = drain(p.chat(req.clone()).await.unwrap()).await;
    assert_eq!(first[0], ChatEvent::TextDelta("Working. ".into()));
    let ChatEvent::ToolCall(call) = &first[1] else {
        panic!("{first:?}")
    };
    assert_eq!(
        (
            call.id.as_str(),
            call.name.as_str(),
            call.arguments["x"].clone()
        ),
        ("call-1", "desktop", serde_json::json!(1))
    );
    assert_eq!(first.last(), Some(&ChatEvent::Done));

    let mut next = req;
    next.messages.push(Message::tool("call-1", "clicked"));
    next.messages
        .push(Message::user("Screen now.").with_image(vec![4]));
    let second = drain(p.chat(next).await.unwrap()).await;
    assert_eq!(
        second,
        vec![ChatEvent::TextDelta("Done.".into()), ChatEvent::Done]
    );
}
