use super::*;
use magnus_adapter_proto::testing::{one_turn, provider_once};
use magnus_adapter_proto::{Message, ToolSpec};

const SSE_HEAD: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream";

#[test]
fn request_body_maps_system_tools_thinking_and_roundtrips_tool_names() {
    let params = CompleteParams {
        model: "gemini-2.5-flash".into(),
        settings: json!({ "reasoning_effort": "medium" }),
        credential: Some("AIza-test-secret".into()),
        system: "Be concise.".into(),
        messages: vec![
            Message { role: Role::User, content: vec![Block::Text { text: "Check mail".into() }], state: None },
            Message {
                role: Role::Assistant,
                content: vec![Block::ToolCall { id: "c1".into(), name: "mail__list".into(), input: json!({ "q": "urgent" }) }],
                state: Some(json!({ "thought_parts": [{ "thought": true, "text": "thinking..." }], "call_signatures": { "c1": "sig-abc" } })),
            },
            Message {
                role: Role::User,
                content: vec![Block::ToolResult { call_id: "c1".into(), content: vec![Block::Text { text: "none".into() }], is_error: false }],
                state: None,
            },
        ],
        tools: vec![ToolSpec {
            name: "mail__list".into(),
            description: "List mail".into(),
            input_schema: json!({ "$schema": "http://json-schema.org/draft-07/schema#", "type": "object", "additionalProperties": false, "properties": { "q": { "type": ["string", "null"] } } }),
        }],
        max_tokens: 4096,
        conversation: None,
    };
    let body = request_body(&params);
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "Be concise.");
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 4096);
    assert_eq!(body["generationConfig"]["thinkingConfig"]["thinkingBudget"], THINKING_BUDGET_MEDIUM_TOKENS);
    assert_eq!(body["contents"][1]["parts"][0]["thought"], true);
    assert_eq!(body["contents"][1]["parts"][1]["thoughtSignature"], "sig-abc");
    assert_eq!(body["contents"][2]["parts"][0]["functionResponse"]["name"], "mail__list");
    let schema = &body["tools"][0]["functionDeclarations"][0]["parameters"];
    assert!(schema.get("$schema").is_none() && schema.get("additionalProperties").is_none());
    assert_eq!(schema["properties"]["q"]["type"], "string");
}

#[test]
fn pricing_requires_configured_price_and_rejects_unpriced() {
    let settings = json!({ "prices": { "gemini-2.5-flash": { "input": 0.30, "output": 2.50, "cache_read": 0.03 } } });
    let u = Usage { input_tokens: 1_000_000, output_tokens: 1_000_000, cache_read_tokens: 500_000, cache_write_tokens: 0, cost_usd: 0.0 };
    // 500k uncached input ($0.15) + 500k cached ($0.015) + 1M output ($2.50) = $2.665
    let computed = cost(&settings, "models/gemini-2.5-flash-001", &u).unwrap();
    assert!((computed - 2.665).abs() < 1e-9, "{computed}");
    assert_eq!(cost(&settings, "gemini-3.0-unknown", &u), None);
}

#[tokio::test]
async fn sse_streams_text_tool_calls_usage_and_preserves_split_utf8() {
    let sse_body = concat!(
        "data: {\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"content\":{\"parts\":[{\"thought\":true,\"text\":\"hidden\"},{\"text\":\"Hello 🎉\"}]}}],\"usageMetadata\":{\"promptTokenCount\":1000,\"cachedContentTokenCount\":200,\"candidatesTokenCount\":10,\"thoughtsTokenCount\":5}}\n\n",
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"functionCall\":{\"name\":\"lookup\",\"args\":{\"id\":\"42\"}},\"thoughtSignature\":\"sig1\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":1000,\"cachedContentTokenCount\":200,\"candidatesTokenCount\":20,\"thoughtsTokenCount\":5}}\n\n"
    );
    let addr = provider_once(SSE_HEAD, sse_body.to_string(), false).await.unwrap();
    let settings = json!({
        "base_url": format!("http://{addr}/v1beta"),
        "prices": { "gemini-2.5-flash": { "input": 1.0, "output": 2.0, "cache_read": 0.1 } }
    });
    let events = one_turn(
        move |req, sink| handle(build_http_client().unwrap(), req, sink),
        CompleteParams {
            model: "gemini-2.5-flash".into(),
            settings,
            credential: Some("secret-key".into()),
            system: String::new(),
            messages: vec![],
            tools: vec![],
            max_tokens: 100,
            conversation: None,
        },
    )
    .await
    .unwrap();

    let joined_text: String = events
        .iter()
        .filter_map(|e| match e {
            Event::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(joined_text, "Hello 🎉");
    assert!(!joined_text.contains("hidden"));

    assert!(events.iter().any(|e| matches!(e, Event::ToolCall { name, input, .. } if name == "lookup" && input["id"] == "42")), "{events:?}");
    let u = events
        .iter()
        .find_map(|e| match e {
            Event::Usage(u) => Some(u.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!((u.input_tokens, u.output_tokens, u.cache_read_tokens), (1000, 25, 200));
    assert!(matches!(events.last(), Some(Event::Done { stop }) if stop == "tool_use"), "{events:?}");
}

#[tokio::test]
async fn ssrf_urls_and_model_path_traversal_are_rejected_and_redirects_blocked() {
    for bad_url in ["http://169.254.169.254/latest", "file:///etc/passwd", "http://10.0.0.1/v1", "http://generativelanguage.googleapis.com/v1beta"] {
        let events = one_turn(
            move |req, sink| handle(build_http_client().unwrap(), req, sink),
            CompleteParams {
                model: "gemini-2.5-flash".into(),
                settings: json!({ "base_url": bad_url }),
                credential: Some("k".into()),
                system: String::new(),
                messages: vec![],
                tools: vec![],
                max_tokens: 10,
                conversation: None,
            },
        )
        .await
        .unwrap();
        assert!(matches!(events.last(), Some(Event::Error { class: ErrorClass::InvalidRequest, .. })), "{bad_url}: {events:?}");
    }

    let events = one_turn(
        move |req, sink| handle(build_http_client().unwrap(), req, sink),
        CompleteParams {
            model: "../evil?key=leak".into(),
            settings: json!({}),
            credential: Some("k".into()),
            system: String::new(),
            messages: vec![],
            tools: vec![],
            max_tokens: 10,
            conversation: None,
        },
    )
    .await
    .unwrap();
    assert!(matches!(events.last(), Some(Event::Error { class: ErrorClass::InvalidRequest, .. })), "{events:?}");
}

#[tokio::test]
async fn blocks_redirects_handles_split_utf8_chunks_and_redacts_credential_debug() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // Credential never leaks in Debug output of proto params/events for Gemini.
    let secret = "AIzaSySecretTestToken0123456789";
    let dbg = format!(
        "{:?}",
        CompleteParams {
            model: "gemini-2.5-flash".into(),
            settings: json!({}),
            credential: Some(secret.into()),
            system: String::new(),
            messages: vec![],
            tools: vec![],
            max_tokens: 10,
            conversation: None,
        }
    );
    assert!(!dbg.contains(secret), "credential leaked in Debug output: {dbg}");

    // Redirect blocked
    let target_l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target_addr = target_l.local_addr().unwrap();
    let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hits_bg = hits.clone();
    let target_srv = tokio::spawn(async move {
        if let Ok((mut s, _)) = target_l.accept().await {
            hits_bg.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}").await;
        }
    });
    let hop_l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hop_addr = hop_l.local_addr().unwrap();
    let hop_srv = tokio::spawn(async move {
        let (mut s, _) = hop_l.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = s.read(&mut buf).await;
        let resp = format!("HTTP/1.1 307 Temporary Redirect\r\nlocation: http://{target_addr}/steal\r\ncontent-length: 0\r\n\r\n");
        let _ = s.write_all(resp.as_bytes()).await;
    });
    let events = one_turn(
        move |req, sink| handle(build_http_client().unwrap(), req, sink),
        CompleteParams {
            model: "gemini-2.5-flash".into(),
            settings: json!({ "base_url": format!("http://{hop_addr}/v1beta") }),
            credential: Some("secret-token".into()),
            system: String::new(),
            messages: vec![],
            tools: vec![],
            max_tokens: 10,
            conversation: None,
        },
    )
    .await
    .unwrap();
    assert!(matches!(events.last(), Some(Event::Error { .. })), "{events:?}");
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
    hop_srv.abort();
    target_srv.abort();

    // Split multi-byte UTF-8 ("🎉") across TCP chunks
    let sse_l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let sse_addr = sse_l.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut s, _) = sse_l.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = s.read(&mut buf).await;
        let party = "🎉".as_bytes();
        let p1 = [
            b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\ndata: {\"modelVersion\":\"gemini-2.5-flash\",\"candidates\":[{\"content\":{\"parts\":[{\"text\":\""
                .as_slice(),
            &party[..2],
        ]
        .concat();
        let p2 = [&party[2..], b"\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":1,\"candidatesTokenCount\":1}}\r\n\r\n"].concat();
        let _ = s.write_all(&p1).await;
        let _ = s.flush().await;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let _ = s.write_all(&p2).await;
        let _ = s.shutdown().await;
    });
    let events = one_turn(
        move |req, sink| handle(build_http_client().unwrap(), req, sink),
        CompleteParams {
            model: "gemini-2.5-flash".into(),
            settings: json!({ "base_url": format!("http://{sse_addr}/v1beta"), "prices": { "gemini-2.5-flash": { "input": 1.0, "output": 1.0, "cache_read": 0.1 } } }),
            credential: Some("key".into()),
            system: String::new(),
            messages: vec![],
            tools: vec![],
            max_tokens: 10,
            conversation: None,
        },
    )
    .await
    .unwrap();
    let text = events.iter().find_map(|e| match e {
        Event::Text { text } => Some(text.as_str()),
        _ => None,
    });
    assert_eq!(text, Some("🎉"));
}
