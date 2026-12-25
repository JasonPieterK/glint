//! Chat wires against a local mock server: Chat Completions, Responses, Gemini and model catalogs.
mod common;

use common::{Reply, collect, serve};
use glint_ai::*;
use serde_json::json;

fn req_with_tool() -> ChatRequest {
    ChatRequest {
        messages: vec![
            Message::system("sys"),
            Message::user("open notepad").with_image(vec![1, 2, 3]),
        ],
        tools: vec![Tool {
            name: "desktop".into(),
            description: "d".into(),
            parameters: json!({"type": "object"}),
        }],
        schema: None,
    }
}

fn tool_call(events: &[ChatEvent]) -> ToolCall {
    events
        .iter()
        .find_map(|e| {
            if let ChatEvent::ToolCall(c) = e {
                Some(c.clone())
            } else {
                None
            }
        })
        .expect("no tool call")
}

#[tokio::test]
async fn chat_completions_joins_split_chunks_and_tool_arguments() {
    let mock = serve(|_| {
        Reply::sse(&[
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hel",
            "lo\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"function\":{\"name\":\"desk",
            "top\",\"arguments\":\"{\\\"steps\\\":\"}}]}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"[1]}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        ])
    })
    .await;
    let p = OpenAiCompat::new(CompatParams {
        id: ProviderId::Custom,
        label: "Mock".into(),
        base_url: format!("{}/v1", mock.root),
        api_version: None,
        model: "m".into(),
        key: Some("test-key".into()),
        auth_header: None,
        extra_headers: vec![],
        extra_body: json!({}),
    })
    .unwrap();
    let events = collect(p.chat(req_with_tool()).await.unwrap()).await;
    assert_eq!(events[0], ChatEvent::TextDelta("Hello".into()));
    let call = tool_call(&events);
    assert_eq!((call.id.as_str(), call.name.as_str()), ("c1", "desktop"));
    assert_eq!(call.arguments, json!({"steps": [1]}));
    assert_eq!(events.last(), Some(&ChatEvent::Done));
    let seen = mock.last();
    assert_eq!(seen.path, "/v1/chat/completions");
    assert_eq!(seen.header("authorization"), Some("Bearer test-key"));
    assert_eq!(
        seen.json()["messages"][1]["content"][1]["image_url"]["url"],
        "data:image/jpeg;base64,AQID"
    );
}

#[tokio::test]
async fn chat_completions_truncated_stream_is_an_error() {
    let mock =
        serve(|_| Reply::sse(&["data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n"]))
            .await;
    let p = ProviderRegistry::build_http(
        &ProviderConfig {
            base_url: Some(mock.root.clone()),
            model: Some("m".into()),
            ..serde_json::from_value(json!({"id": "custom"})).unwrap()
        },
        None,
    )
    .unwrap();
    let events = collect(
        p.chat(ChatRequest {
            messages: vec![Message::user("x")],
            tools: vec![],
            schema: None,
        })
        .await
        .unwrap(),
    )
    .await;
    assert!(matches!(events.last(), Some(ChatEvent::Error(_))));
}

#[tokio::test]
async fn responses_streams_text_tools_and_replays_output() {
    let completed = json!({"type": "response.completed", "response": {"status": "completed", "output": [
        {"type": "reasoning", "id": "rs_1", "encrypted_content": "enc"},
        {"type": "function_call", "call_id": "call_1", "name": "desktop", "arguments": "{\"a\":1}", "status": "completed"}]}});
    let body = format!("data: {completed}\n\n");
    let (first, rest) = body.split_at(40);
    let (first, rest) = (first.to_string(), rest.to_string());
    let mock = serve(move |_| {
        Reply::sse(&[
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"On\"}\n\n",
            &first,
            &rest,
        ])
    })
    .await;
    let cfg: ProviderConfig = serde_json::from_value(
        json!({"id": "openai", "base_url": format!("{}/v1", mock.root), "model": "gpt-test"}),
    )
    .unwrap();
    let p = ProviderRegistry::build_http(&cfg, Some("test-key".into())).unwrap();
    let events = collect(p.chat(req_with_tool()).await.unwrap()).await;
    assert_eq!(events[0], ChatEvent::TextDelta("On".into()));
    let call = tool_call(&events);
    assert_eq!(
        (call.id.as_str(), call.arguments["a"].clone()),
        ("call_1", json!(1))
    );
    assert_eq!(events.last(), Some(&ChatEvent::Done));
    let seen = mock.last();
    assert_eq!(seen.path, "/v1/responses");
    let b = seen.json();
    assert_eq!(
        (
            b["store"].clone(),
            b["input"][0]["content"][0]["text"].clone(),
            b["tools"][0]["name"].clone()
        ),
        (json!(false), json!("sys"), json!("desktop"))
    );
    assert_eq!(b["input"][1]["content"][1]["type"], "input_image");
    assert_eq!(b["reasoning"]["effort"], "low");

    // The next request replays the reasoning item and answers the call.
    let mut again = req_with_tool();
    let mut a = Message::assistant("");
    a.tool_calls.push(call);
    again.messages.extend([a, Message::tool("call_1", "done")]);
    let _ = collect(p.chat(again).await.unwrap()).await;
    let b = mock.last().json();
    assert_eq!(b["input"][2]["type"], "reasoning");
    assert_eq!(b["input"][4]["type"], "function_call_output");
}

#[tokio::test]
async fn responses_failed_event_is_an_error() {
    let mock = serve(|_| Reply::sse(&["data: {\"type\":\"response.failed\"}\n\n"])).await;
    let cfg: ProviderConfig =
        serde_json::from_value(json!({"id": "openai", "base_url": mock.root, "model": "m"}))
            .unwrap();
    let p = ProviderRegistry::build_http(&cfg, Some("k".into())).unwrap();
    let events = collect(p.chat(req_with_tool()).await.unwrap()).await;
    assert!(matches!(events[0], ChatEvent::Error(_)));
}

#[tokio::test]
async fn gemini_streams_text_and_function_call_with_header_key() {
    let mock = serve(|_| {
        Reply::sse(&[
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"te",
            "xt\":\"Hi\"}]}}]}\r\n\r\n",
            "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"desktop\",\"args\":{\"a\":2}},\"thoughtSignature\":\"sig\"}]},\"finishReason\":\"STOP\"}]}\n\n",
        ])
    })
    .await;
    let g = Gemini::new(GeminiParams {
        base_url: format!("{}/v1beta", mock.root),
        model: "gem".into(),
        key: "test-key".into(),
        extra_body: json!({}),
    })
    .unwrap();
    let events = collect(g.chat(req_with_tool()).await.unwrap()).await;
    assert_eq!(events[0], ChatEvent::TextDelta("Hi".into()));
    let call = tool_call(&events);
    assert_eq!(call.arguments["a"], 2);
    assert_eq!(call.extra, Some(json!({"thoughtSignature": "sig"})));
    let seen = mock.last();
    assert_eq!(
        seen.path,
        "/v1beta/models/gem:streamGenerateContent?alt=sse"
    );
    assert_eq!(seen.header("x-goog-api-key"), Some("test-key"));
    assert!(!seen.path.contains("test-key"));
}

#[tokio::test]
async fn catalogs_list_and_resolve_substitutes_missing_models() {
    let mock = serve(|r| {
        if r.path.starts_with("/v1beta/models") {
            Reply::json(json!({"models": [
                {"name": "models/gemini-4-neon", "supportedGenerationMethods": ["generateContent"]},
                {"name": "models/embed", "supportedGenerationMethods": ["embedContent"]}]}))
        } else {
            Reply::json(json!({"data": [{"id": "gpt-6.1-terra"}, {"id": "gpt-6-luna"}, {"id": "text-embedding-3"}]}))
        }
    })
    .await;

    let cfg = |id: &str, base: String, model: &str| -> ProviderConfig {
        serde_json::from_value(json!({"id": id, "base_url": base, "model": model})).unwrap()
    };
    let openai = cfg("openai", format!("{}/v1", mock.root), "gpt-6.1-terra");
    let list = ProviderRegistry::list_models_with_key(&openai, Some("k".into()))
        .await
        .unwrap();
    assert_eq!(
        list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        ["gpt-6-luna", "gpt-6.1-terra"]
    );
    assert_eq!(mock.last().header("authorization"), Some("Bearer k"));
    let kept = ProviderRegistry::resolve_from(&openai, list.clone()).unwrap();
    assert!(!kept.substituted);
    let gone = cfg(
        "openai",
        openai.base_url.clone().unwrap(),
        "gpt-6.1-terra-old",
    );
    let sub = ProviderRegistry::resolve_from(&gone, list).unwrap();
    assert!(sub.substituted && sub.model == "gpt-6.1-terra");

    let gem = cfg(
        "gemini",
        format!("{}/v1beta", mock.root),
        "gemini-4-neon-old",
    );
    let list = ProviderRegistry::list_models_with_key(&gem, Some("k".into()))
        .await
        .unwrap();
    assert_eq!(mock.last().header("x-goog-api-key"), Some("k"));
    let sub = ProviderRegistry::resolve_from(&gem, list).unwrap();
    assert_eq!(
        (sub.model.as_str(), sub.substituted),
        ("gemini-4-neon", true)
    );

    // A key is required for OpenAI but not for a custom server.
    assert!(
        ProviderRegistry::list_models_with_key(&openai, None)
            .await
            .is_err()
    );
    let custom = cfg("custom", format!("{}/v1", mock.root), "x");
    assert!(
        ProviderRegistry::list_models_with_key(&custom, None)
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn local_lists_its_single_model_without_a_server() {
    let cfg: ProviderConfig = serde_json::from_value(json!({"id": "local"})).unwrap();
    let list = ProviderRegistry::list_models_with_key(&cfg, None)
        .await
        .unwrap();
    assert_eq!(list.len(), 1);
}
