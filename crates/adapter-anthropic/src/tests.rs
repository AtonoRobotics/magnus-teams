//! A turn that fails partway still says what Anthropic charged for it, so
//! the kernel books the failed call ("charged, then failed").

use super::*;
use magnus_adapter_proto::testing::{one_turn, provider_once};
use magnus_adapter_proto::CompleteParams;

const SSE: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream";

/// The prompt Anthropic counted at `message_start`.
const START: &str =
    "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-sonnet-test\",\"usage\":{\"input_tokens\":1000,\"output_tokens\":1}}}\n\n";

async fn turn(body: String, chunked: bool) -> Vec<Event> {
    let addr = provider_once(SSE, body, chunked).await.unwrap();
    let settings = json!({ "base_url": format!("http://{addr}") });
    let p = CompleteParams {
        model: "claude-sonnet-test".into(),
        settings,
        credential: Some("key".into()),
        system: String::new(),
        messages: vec![],
        tools: vec![],
        max_tokens: 10,
        conversation: None,
    };
    one_turn(move |req, sink| handle(reqwest::Client::new(), req, sink), p).await.unwrap()
}

/// The usage sent before the turn's error, and the error's class.
fn charged_then(events: &[Event]) -> (Option<Usage>, Option<ErrorClass>) {
    let usage = events.iter().find_map(|e| match e {
        Event::Usage(u) => Some(u.clone()),
        _ => None,
    });
    let error = match events.last() {
        Some(Event::Error { class, .. }) => Some(*class),
        _ => None,
    };
    (usage, error)
}

fn assert_charged(events: &[Event], class: ErrorClass) {
    let (usage, error) = charged_then(events);
    assert_eq!(error, Some(class), "{events:?}");
    let Some(u) = usage else { panic!("the failed turn said nothing of what it cost: {events:?}") };
    assert_eq!(u.input_tokens, 1000);
    // 1000 input tokens and 1 output at $2 and $10 a million.
    assert!((u.cost_usd - 0.00201).abs() < 1e-9, "{}", u.cost_usd);
}

/// Anthropic answers "overloaded" partway through a reply.
#[tokio::test]
async fn an_overloaded_stream_says_what_it_cost() {
    let body = format!("{START}event: error\ndata: {{\"type\":\"error\",\"error\":{{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}}}\n\n");
    assert_charged(&turn(body, false).await, ErrorClass::Unavailable);
}

/// A tool call whose input is not JSON.
#[tokio::test]
async fn a_tool_call_that_is_not_json_says_what_it_cost() {
    let body = format!(
        "{START}data: {{\"type\":\"content_block_start\",\"index\":0,\"content_block\":{{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"x\"}}}}\n\n\
         data: {{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"input_json_delta\",\"partial_json\":\"{{not json\"}}}}\n\n\
         data: {{\"type\":\"content_block_stop\",\"index\":0}}\n\n"
    );
    assert_charged(&turn(body, false).await, ErrorClass::Malformed);
}

/// The stream breaks after the prompt was counted.
#[tokio::test]
async fn a_broken_stream_says_what_it_cost() {
    assert_charged(&turn(START.to_string(), true).await, ErrorClass::Unavailable);
}

/// A stream that broke before anything was counted sends no usage.
#[tokio::test]
async fn a_stream_that_broke_before_any_count_sends_none() {
    let (usage, error) = charged_then(&turn("data: {\"type\":\"ping\"}\n\n".to_string(), true).await);
    assert_eq!((usage.map(|u| u.input_tokens), error), (None, Some(ErrorClass::Unavailable)));
}

/// Each turn marks the instructions and the conversation so far for the
/// cache, so the next turn reads them back rather than paying for them
/// again. Before, nothing was marked and every turn paid for all of it.
#[test]
fn each_turn_caches_the_instructions_and_the_conversation_so_far() {
    let text = |role, t: &str| proto::Message { role, content: vec![Block::Text { text: t.into() }], state: None };
    let messages = [text(Role::User, "Compare the prices."), text(Role::Assistant, "Looking."), text(Role::User, "And Coda?")];
    let tools = [
        proto::ToolSpec { name: "a".into(), description: "first".into(), input_schema: json!({"type":"object"}) },
        proto::ToolSpec { name: "b".into(), description: "second".into(), input_schema: json!({"type":"object"}) },
    ];
    let body = request_body("claude-sonnet-test", &json!({}), "SYS", &messages, &tools, 10);
    assert_eq!(body["system"], json!([{ "type": "text", "text": "SYS", "cache_control": { "type": "ephemeral" } }]));
    assert!(body["tools"][0].get("cache_control").is_none());
    assert_eq!(body["tools"][1]["cache_control"], json!({ "type": "ephemeral" }));
    let marked: Vec<bool> = body["messages"].as_array().unwrap().iter().map(|m| m["content"][0].get("cache_control").is_some()).collect();
    assert_eq!(marked, [false, false, true], "only the latest message is the cache's end");
    let empty = request_body("claude-sonnet-test", &json!({}), "", &[], &[], 10);
    assert_eq!(empty["system"], json!(""), "an empty system prompt was sent as a block");
}

#[test]
fn thinking_is_adaptive_where_the_model_takes_it() {
    let level = |l: &str| json!({ "reasoning_effort": l });
    let body = request_body("claude-opus-5-5", &level("high"), "SYS", &[], &[], 16000);
    assert_eq!(body["thinking"], json!({ "type": "adaptive" }));
    assert_eq!(body["output_config"], json!({ "effort": "high" }));
    assert!(body["thinking"].get("budget_tokens").is_none(), "a fixed budget is rejected by current models");
    assert_eq!(request_body("claude-opus-5-5", &level("off"), "", &[], &[], 10)["output_config"]["effort"], "low", "off cannot disable thinking here");
    let auto = request_body("claude-opus-5-5", &json!({}), "", &[], &[], 10);
    assert_eq!(auto["thinking"]["type"], "adaptive");
    assert!(auto.get("output_config").is_none(), "no level sends no effort");
    for m in ["claude-opus-4-6", "claude-sonnet-4-6", "claude-opus-4-8", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2"] {
        assert_eq!(request_body(m, &level("low"), "", &[], &[], 10)["thinking"]["type"], "adaptive", "{m}");
    }
    for m in ["claude-haiku-4-5", "claude-sonnet-4-5", "claude-opus-4-1", "claude-sonnet-4", "claude-sonnet-4-20250514", "claude-3-7-sonnet-latest"] {
        let b = request_body(m, &level("medium"), "", &[], &[], 16000);
        assert_eq!(b["thinking"], json!({ "type": "enabled", "budget_tokens": 8192 }), "{m}");
        let high = request_body(m, &level("high"), "", &[], &[], 16000);
        assert_eq!(high["thinking"], json!({ "type": "enabled", "budget_tokens": 14976 }), "{m} high budget exceeded default max_tokens");
        assert!(request_body(m, &level("low"), "", &[], &[], 1024).get("thinking").is_none(), "{m} sent thinking budget >= max_tokens=1024");
        assert!(request_body(m, &json!({}), "", &[], &[], 16000).get("thinking").is_none(), "{m} thought with no level and no budget");
    }
}
