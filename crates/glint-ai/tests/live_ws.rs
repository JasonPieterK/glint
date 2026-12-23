//! Live sessions against a local WebSocket server: OpenAI Realtime and Gemini Live.
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use glint_ai::*;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::Message as Ws;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};

async fn next_event(s: &mut LiveSession) -> LiveEvent {
    tokio::time::timeout(Duration::from_secs(10), s.events.recv())
        .await
        .expect("no event")
        .expect("closed")
}

fn text_json(m: Ws) -> Value {
    match m {
        Ws::Text(t) => serde_json::from_str(t.as_str()).unwrap(),
        Ws::Binary(b) => serde_json::from_slice(&b).unwrap(),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn openai_realtime_handshake_audio_and_tool_call() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (seen_tx, seen_rx) = oneshot::channel();
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut head = (String::new(), String::new());
        let cb = |req: &Request, resp: Response| {
            head = (
                req.headers()
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or_default()
                    .to_string(),
                req.uri().to_string(),
            );
            Ok(resp)
        };
        let mut ws = tokio_tungstenite::accept_hdr_async(sock, cb).await.unwrap();
        let setup = text_json(ws.next().await.unwrap().unwrap());
        ws.send(Ws::text(
            json!({"type": "response.output_audio.delta", "delta": "AQID"}).to_string(),
        ))
        .await
        .unwrap();
        let done = json!({"type": "response.done", "response": {"status": "completed", "output": [
            {"type": "function_call", "call_id": "c1", "name": "desktop", "arguments": "{\"a\":1}"}]}});
        ws.send(Ws::text(done.to_string())).await.unwrap();
        let audio = text_json(ws.next().await.unwrap().unwrap());
        let _ = seen_tx.send((head, setup, audio));
        let _ = ws.next().await;
    });

    let cfg = LiveConfig {
        api_key: "test-key".into(),
        base_url: format!("ws://{addr}/v1/realtime"),
        instructions: "i".into(),
        audio_out: true,
        tools: vec![Tool {
            name: "desktop".into(),
            description: "d".into(),
            parameters: json!({"type": "object"}),
        }],
        ..Default::default()
    };
    let mut session = connect_openai_realtime(&cfg).await.unwrap();
    assert_eq!(
        next_event(&mut session).await,
        LiveEvent::AudioDelta(vec![1, 2, 3])
    );
    match next_event(&mut session).await {
        LiveEvent::ToolCall(c) => assert_eq!(
            (c.id.as_str(), c.name.as_str(), c.arguments["a"].clone()),
            ("c1", "desktop", json!(1))
        ),
        e => panic!("{e:?}"),
    }
    session
        .input
        .send(LiveInput::Audio(vec![9, 9]))
        .await
        .unwrap();
    let ((auth, uri), setup, audio) = tokio::time::timeout(Duration::from_secs(10), seen_rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(auth, "Bearer test-key");
    assert!(uri.starts_with("/v1/realtime?model="));
    assert_eq!(setup["type"], "session.update");
    assert_eq!(setup["session"]["tools"][0]["name"], "desktop");
    assert_eq!(audio["type"], "input_audio_buffer.append");
}

#[tokio::test]
async fn gemini_live_waits_for_setup_complete_then_streams() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (seen_tx, seen_rx) = oneshot::channel();
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut uri = String::new();
        let cb = |req: &Request, resp: Response| {
            uri = req.uri().to_string();
            Ok(resp)
        };
        let mut ws = tokio_tungstenite::accept_hdr_async(sock, cb).await.unwrap();
        let setup = text_json(ws.next().await.unwrap().unwrap());
        // Gemini sends JSON in binary frames.
        ws.send(Ws::binary(
            json!({"setupComplete": {}}).to_string().into_bytes(),
        ))
        .await
        .unwrap();
        let reply = json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"data": "AQID"}}]}, "turnComplete": true},
            "toolCall": {"functionCalls": [{"id": "g1", "name": "desktop", "args": {"b": 2}}]}});
        ws.send(Ws::binary(reply.to_string().into_bytes()))
            .await
            .unwrap();
        let result = text_json(ws.next().await.unwrap().unwrap());
        let _ = seen_tx.send((uri, setup, result));
        let _ = ws.next().await;
    });

    let cfg = LiveConfig {
        api_key: "test-key".into(),
        base_url: format!("ws://{addr}/ws/live"),
        model: "gemini-live-test".into(),
        instructions: "i".into(),
        audio_out: true,
        ..Default::default()
    };
    let mut session = connect_gemini_live(&cfg).await.unwrap();
    let mut events = vec![];
    while events.len() < 3 {
        events.push(next_event(&mut session).await);
    }
    assert!(events.contains(&LiveEvent::AudioDelta(vec![1, 2, 3])));
    assert!(events.contains(&LiveEvent::TurnDone));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, LiveEvent::ToolCall(c) if c.id == "g1" && c.arguments["b"] == 2))
    );
    session
        .input
        .send(LiveInput::ToolResult {
            id: "g1".into(),
            name: "desktop".into(),
            output: "ok".into(),
        })
        .await
        .unwrap();
    let (uri, setup, result) = tokio::time::timeout(Duration::from_secs(10), seen_rx)
        .await
        .unwrap()
        .unwrap();
    // Gemini Live documents the key as a query parameter only, so it stays in the URL.
    assert_eq!(uri, "/ws/live?key=test-key");
    assert_eq!(setup["setup"]["model"], "models/gemini-live-test");
    assert_eq!(result["toolResponse"]["functionResponses"][0]["id"], "g1");
}

#[tokio::test]
async fn router_live_waits_for_session_then_streams_frames_and_tools() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (seen_tx, seen_rx) = oneshot::channel();
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut head = (String::new(), String::new());
        let cb = |req: &Request, resp: Response| {
            head = (
                req.headers()["authorization"].to_str().unwrap().to_string(),
                req.uri().to_string(),
            );
            Ok(resp)
        };
        let mut ws = tokio_tungstenite::accept_hdr_async(sock, cb).await.unwrap();
        let send = |v: Value| Ws::text(v.to_string());
        ws.send(send(json!({"type": "session.created"})))
            .await
            .unwrap();
        let setup = text_json(ws.next().await.unwrap().unwrap());
        ws.send(send(json!({"type": "session.updated"})))
            .await
            .unwrap();
        for t in [
            "input_audio_buffer.speech_started",
            "input_audio_buffer.committed",
        ] {
            ws.send(send(json!({"type": t}))).await.unwrap();
        }
        ws.send(send(
            json!({"type": "response.done", "response": {"status": "completed", "output": [
            {"type": "function_call", "call_id": "r1", "name": "desktop", "arguments": "{}"}]}}),
        ))
        .await
        .unwrap();
        let mut got = vec![];
        for _ in 0..3 {
            got.push(text_json(ws.next().await.unwrap().unwrap()));
        }
        let _ = seen_tx.send((head, setup, got));
        let _ = ws.next().await;
    });

    let cfg = LiveConfig {
        api_key: "test-key".into(),
        base_url: format!("ws://{addr}/api/alpha/realtime"),
        audio_out: true,
        ..Default::default()
    };
    let mut session = connect_router_live(&cfg).await.unwrap();
    // No speech events reach the app: the server starts the reply itself.
    assert_eq!(next_event(&mut session).await, LiveEvent::Interrupted);
    assert!(matches!(next_event(&mut session).await, LiveEvent::ToolCall(c) if c.id == "r1"));
    let reply = LiveInput::ToolReply {
        id: "r1".into(),
        name: "desktop".into(),
        output: "ok".into(),
        frame: Some(vec![1, 2, 3]),
        last: true,
    };
    session.input.send(reply).await.unwrap();
    let ((auth, uri), setup, got) = tokio::time::timeout(Duration::from_secs(10), seen_rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(auth, "Bearer test-key");
    assert_eq!(uri, "/api/alpha/realtime?model=google%2Fgemini-3.8-live");
    assert_eq!(setup["type"], "session.update");
    assert_eq!(got[0]["item"]["type"], "function_call_output");
    assert_eq!(got[1]["item"]["content"][0]["type"], "input_image");
    assert_eq!(got[2]["type"], "response.create");
}

#[tokio::test]
async fn gemini_live_fails_when_setup_never_completes() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (sock, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
        let _ = ws.next().await;
        let _ = ws.close(None).await;
    });
    let cfg = LiveConfig {
        api_key: "k".into(),
        base_url: format!("ws://{addr}/x"),
        ..Default::default()
    };
    assert!(connect_gemini_live(&cfg).await.is_err());
}
