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
    assert_eq!(
        first[2..],
        [
            ChatEvent::Usage {
                input: 100,
                cached: 60,
                output: 5
            },
            ChatEvent::Done
        ]
    );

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

fn goal(text: &str) -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message::system("s"),
            Message::user(text).with_image(vec![1]),
        ],
        ..Default::default()
    }
}

fn calls(events: &[ChatEvent]) -> Vec<ToolCall> {
    let call = |e: &ChatEvent| match e {
        ChatEvent::ToolCall(c) => Some(c.clone()),
        _ => None,
    };
    events.iter().filter_map(call).collect()
}

/// Add the reply, one result for each call and a new screen, as the agent does.
fn next_turn(req: &mut ChatRequest, calls: Vec<ToolCall>) {
    for m in &mut req.messages {
        m.images.clear();
    }
    let results: Vec<_> = calls
        .iter()
        .map(|c| Message::tool(c.id.clone(), "ok"))
        .collect();
    let mut a = Message::assistant("");
    a.tool_calls = calls;
    req.messages.push(a);
    req.messages.extend(results);
    req.messages
        .push(Message::user("Screen now.").with_image(vec![2]));
}

/// What the fake server saw, from the end of its last reply.
fn report(events: &[ChatEvent]) -> serde_json::Value {
    let text: String = events
        .iter()
        .filter_map(|e| match e {
            ChatEvent::TextDelta(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    serde_json::from_str(&text[text.find('{').expect("no report")..]).unwrap()
}

async fn provider() -> CodexProvider {
    CodexProvider::start(Some(&fake()), None).await.unwrap()
}

#[tokio::test]
async fn parallel_calls_arrive_in_one_reply_and_all_get_an_answer() {
    let p = provider().await;
    let mut req = goal("parallel report");
    let first = calls(&drain(p.chat(req.clone()).await.unwrap()).await);
    assert_eq!(first.len(), 2);
    next_turn(&mut req, first);
    let r = report(&drain(p.chat(req).await.unwrap()).await);
    assert_eq!(
        (r["calls"].clone(), r["refused"].clone()),
        (2.into(), 0.into())
    );
}

#[tokio::test]
async fn a_call_after_the_reply_is_refused_not_lost() {
    let p = provider().await;
    let mut req = goal("late report");
    let first = calls(&drain(p.chat(req.clone()).await.unwrap()).await);
    assert_eq!(first.len(), 1);
    // The action takes a while, and the second call comes in.
    tokio::time::sleep(Duration::from_millis(300)).await;
    next_turn(&mut req, first);
    let events = drain(p.chat(req).await.unwrap()).await;
    assert!(calls(&events).is_empty(), "a call for the old screen ran");
    let r = report(&events);
    assert_eq!(
        (r["calls"].clone(), r["refused"].clone()),
        (2.into(), 1.into())
    );
}

#[tokio::test]
async fn an_open_call_or_a_stop_does_not_hang_the_next_task() {
    let p = provider().await;
    // Task 1 ends with an open call.
    drain(p.chat(goal("one")).await.unwrap()).await;
    // Task 2 is stopped at its first event.
    let mut stream = p.chat(goal("two")).await.unwrap();
    stream.next().await.unwrap();
    drop(stream);
    let mut req = goal("three report");
    let first = calls(&drain(p.chat(req.clone()).await.unwrap()).await);
    next_turn(&mut req, first);
    let r = report(&drain(p.chat(req).await.unwrap()).await);
    assert_eq!(r["interrupted"], serde_json::json!(["t1", "t2"]));
    assert_eq!(r["threads"], 3);
}

/// The app leaves its single-thread runtime right after Stop, so no spawned task runs.
#[test]
fn stop_reaches_codex_without_a_running_runtime() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let p = rt.block_on(provider());
    let mark = std::env::temp_dir().join(format!("glint-stop-{}", std::process::id()));
    rt.block_on(async {
        let mut s = p
            .chat(goal(&format!("mark={}", mark.display())))
            .await
            .unwrap();
        s.next().await.unwrap();
    });
    let stopped = (0..50).any(|_| {
        std::thread::sleep(Duration::from_millis(20));
        mark.exists()
    });
    let _ = std::fs::remove_file(&mark);
    assert!(stopped);
    let _guard = rt.enter();
    drop(p);
}

#[tokio::test]
async fn a_long_task_keeps_few_screens_and_its_history() {
    let p = provider().await;
    p.warm(goal("")).await;
    let mut req = goal("steps report");
    for _ in 0..9 {
        let c = calls(&drain(p.chat(req.clone()).await.unwrap()).await);
        assert_eq!(c.len(), 1);
        next_turn(&mut req, c);
    }
    let r = report(&drain(p.chat(req).await.unwrap()).await);
    println!("codex, 10 replies: {r}");
    // One thread for all ten replies reads 55 screens.
    assert_eq!(r["images_read"], 1 + 2 + 3 + 4 + 1 + 2 + 3 + 4 + 1 + 2);
    assert_eq!(r["threads"], 3);
    let goal = r["goal"].as_str().unwrap();
    assert!(goal.starts_with("steps report\nYou called desktop"));
    assert!(goal.ends_with("Result: ok\nScreen now."), "{goal}");
}
