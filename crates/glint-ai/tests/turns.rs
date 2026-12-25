//! Speed and retry rules of a turn, against a local server: early calls, one connection, WebSocket turns.
mod server;

use std::time::{Duration, Instant};

use futures_util::StreamExt;
use glint_ai::*;
use serde_json::{Value, json};
use server::*;

/// A Chat Completions reply with one call. The counts come last, as with `include_usage`.
fn compat_reply() -> Vec<Act> {
    let call = json!({"index": 0, "id": "c1", "function": {"name": "click", "arguments": "{}"}});
    vec![
        Act::Send(json!({"choices": [{"delta": {"tool_calls": [call]}}]})),
        Act::Send(json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]})),
        Act::Send(
            json!({"choices": [], "usage": {"prompt_tokens": 50, "completion_tokens": 3,
            "prompt_tokens_details": {"cached_tokens": 40}}}),
        ),
        Act::Send(json!("[DONE]")),
    ]
}

fn has_call(events: &[ChatEvent]) -> usize {
    let is = |e: &&ChatEvent| matches!(e, ChatEvent::ToolCall(_));
    events.iter().filter(is).count()
}

fn created() -> Act {
    Act::Send(json!({"type": "response.created", "response": {"id": "r"}}))
}

fn one_call() -> Act {
    Act::Send(json!({"type": "response.output_item.done", "item": call_item("c0")}))
}

#[tokio::test]
async fn the_first_call_comes_before_the_reply_ends() {
    for ws in [false, true] {
        let s = serve(ws, |n, _| {
            let mut acts = call_reply(n);
            acts.insert(acts.len() - 1, Act::Sleep(600));
            acts
        })
        .await;
        let p = s.provider("openai");
        let start = Instant::now();
        let mut stream = p.chat(goal("x")).await.unwrap();
        let first = stream.next().await.unwrap();
        assert!(matches!(first, ChatEvent::ToolCall(_)), "{first:?}");
        assert!(start.elapsed() < Duration::from_millis(500), "ws {ws}");
        while stream.next().await.is_some() {}
        let turns = p.take_turns();
        assert_eq!(turns.len(), 1);
        let t = &turns[0];
        assert!(t.first_byte_ms <= t.first_call_ms && t.first_call_ms < Some(500));
        assert!(t.total_ms >= 600, "{t}");
        assert_eq!((t.input, t.cached, t.output), (100, 60, 7));
        assert!(!t.estimated && p.take_turns().is_empty());
    }
}

#[tokio::test]
async fn http_turns_share_the_warm_connection() {
    let s = serve(false, |_, _| compat_reply()).await;
    let p = s.provider("openrouter");
    p.warm(goal("x")).await;
    for _ in 0..3 {
        let events = collect(p.as_ref(), &goal("x")).await;
        assert_eq!(
            events[1..],
            [
                ChatEvent::Usage {
                    input: 50,
                    cached: 40,
                    output: 3
                },
                ChatEvent::Done
            ]
        );
    }
    let seen = s.seen();
    assert_eq!(seen.iter().map(|r| r.conn).collect::<Vec<_>>(), [1, 1, 1]);
    assert_eq!(seen[0].body["stream_options"]["include_usage"], true);
    assert_eq!(seen[0].body["session_id"], "glint");
}

#[tokio::test]
async fn a_server_that_refuses_the_count_option_still_works() {
    let s = serve(false, |_, r| match r.body.get("stream_options") {
        Some(_) => vec![Act::Status(400, None)],
        None => compat_reply(),
    })
    .await;
    let p = s.provider("custom");
    for _ in 0..2 {
        assert_eq!(has_call(&collect(p.as_ref(), &goal("x")).await), 1);
    }
    assert_eq!(s.seen().len(), 3, "the second turn asks once");
}

#[tokio::test]
async fn one_retry_and_only_before_an_action() {
    // What the first request gets, whether the turn works, and the number of requests.
    let cases: [(Vec<Act>, bool, usize); 6] = [
        (vec![Act::Status(429, Some("0"))], true, 2),
        (vec![Act::Status(429, Some("60"))], false, 1),
        (vec![Act::Status(503, None)], true, 2),
        (vec![Act::Status(401, None)], false, 1),
        (vec![created(), Act::Cut], true, 2),
        (vec![created(), one_call(), Act::Cut], false, 1),
    ];
    for (i, (first, works, requests)) in cases.into_iter().enumerate() {
        let s = serve(false, move |n, _| match n {
            0 => first.clone(),
            _ => call_reply(n),
        })
        .await;
        let p = s.provider("openai");
        let last = match p.chat(goal("x")).await {
            Ok(stream) => stream.collect::<Vec<_>>().await.pop(),
            Err(_) => None,
        };
        assert_eq!(last == Some(ChatEvent::Done), works, "case {i}");
        assert_eq!(s.seen().len(), requests, "case {i}");
    }
    let s = serve(false, |_, _| vec![Act::Status(500, None)]).await;
    assert!(s.provider("openai").chat(goal("x")).await.is_err());
    assert_eq!(s.seen().len(), 2);
}

#[tokio::test]
async fn websocket_turns_send_only_new_items() {
    let s = serve(true, |n, _| call_reply(n)).await;
    let p = s.provider_with(json!({"id": "openai", "speed": "fast"}));
    let mut req = goal("Goal: x");
    for _ in 0..5 {
        let events = collect(p.as_ref(), &req).await;
        assert_eq!(has_call(&events), 1);
        next_turn(&mut req, &events, vec![4, 5, 6]);
    }
    // A new task on the same connection.
    collect(p.as_ref(), &goal("Goal: y")).await;

    let seen = s.seen();
    assert!(seen.iter().all(|r| r.ws && r.conn == 1));
    let first = &seen[0].body;
    assert_eq!(first["type"], "response.create");
    assert!(first.get("stream").is_none() && first.get("previous_response_id").is_none());
    assert_eq!(first["service_tier"], "fast");
    assert_eq!(first["prompt_cache_key"], "glint");
    assert_eq!(first["input"].as_array().unwrap().len(), 2);

    let second = &seen[1].body;
    assert_eq!(second["previous_response_id"], "resp_0");
    let input = second["input"].as_array().unwrap();
    assert_eq!(input.len(), 2);
    assert_eq!(input[0]["type"], "function_call_output");
    assert_eq!(input[0]["call_id"], "c0");
    assert_eq!(input[1]["role"], "user");
    assert_eq!(second["tools"], first["tools"]);

    assert_eq!(seen[3].body["previous_response_id"], "resp_2");
    // The server held four screens. The fifth turn sends the short history, with one screen.
    let fifth = &seen[4].body;
    assert!(fifth.get("previous_response_id").is_none());
    assert_eq!(fifth.to_string().matches("input_image").count(), 1);
    assert_eq!(fifth.to_string().matches("encrypted_content\":").count(), 4);
    assert!(seen[5].body.get("previous_response_id").is_none());
}

#[tokio::test]
async fn a_warm_connection_already_has_the_prompt() {
    let s = serve(true, |n, r| match r.body["generate"] == false {
        true => vec![
            Act::Send(json!({"type": "response.created", "response": {"id": "warm"}})),
            Act::Send(json!({"type": "response.completed", "response":
                {"id": "warm", "status": "completed", "output": []}})),
        ],
        false => call_reply(n),
    })
    .await;
    let p = s.provider("openai");
    let mut req = goal("Goal: x");
    let mut start = req.clone();
    start.messages.truncate(1);
    p.warm(start).await;
    let events = collect(p.as_ref(), &req).await;
    next_turn(&mut req, &events, vec![4]);
    collect(p.as_ref(), &req).await;
    let seen = s.seen();
    assert_eq!(seen[1].body["previous_response_id"], "warm");
    assert_eq!(seen[1].body["input"].as_array().unwrap().len(), 1);
    assert_eq!(seen[1].body["input"][0]["role"], "user");
    assert_eq!(seen[2].body["previous_response_id"], "resp_1");
}

#[tokio::test]
async fn fallback_never_repeats_an_action() {
    // The connection drops before anything ran: HTTP takes the turn.
    let s = serve(true, |n, r| match r.ws {
        true => vec![created(), Act::Cut],
        false => call_reply(n),
    })
    .await;
    let events = collect(s.provider("openai").as_ref(), &goal("x")).await;
    assert_eq!(
        (has_call(&events), events.last()),
        (1, Some(&ChatEvent::Done))
    );
    assert_eq!(
        s.seen().iter().map(|r| r.ws).collect::<Vec<_>>(),
        [true, false]
    );

    // It drops after a call: the turn fails and nothing asks again.
    let s = serve(true, |_, _| vec![created(), one_call(), Act::Cut]).await;
    let events = collect(s.provider("openai").as_ref(), &goal("x")).await;
    assert_eq!(has_call(&events), 1);
    assert!(matches!(events.last(), Some(ChatEvent::Error(_))));
    assert_eq!(s.seen().len(), 1);

    // The server lost the response: the whole request goes out again, on a new connection.
    let lost: Value = json!({"type": "error", "status": 400,
        "error": {"code": "previous_response_not_found"}});
    let s = serve(true, move |n, r| match r.body.get("previous_response_id") {
        Some(_) => vec![Act::Send(lost.clone())],
        None => call_reply(n),
    })
    .await;
    let p = s.provider("openai");
    let mut req = goal("x");
    let events = collect(p.as_ref(), &req).await;
    next_turn(&mut req, &events, vec![4]);
    let events = collect(p.as_ref(), &req).await;
    assert_eq!(
        (has_call(&events), events.last()),
        (1, Some(&ChatEvent::Done))
    );
    let seen = s.seen();
    assert!(seen.iter().all(|r| r.ws));
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[2].body["input"].as_array().unwrap().len(), 6);
}
