use super::*;

fn ev(seq: i64, actor: &str, e: Value) -> crate::log::Event {
    crate::log::Event { seq, at: chrono::Utc::now(), actor: actor.into(), ev: serde_json::from_value(e).unwrap() }
}

const WORDS: &str = "she dislikes mornings";

/// A person-only tool's call made through `use_tool`, as the log holds it:
/// the model's reply first, then the kernel's intent and result.
fn noted_through_use_tool() -> Vec<crate::log::Event> {
    let input = json!({ "name": "relationship_note", "input": { "action": "add", "text": WORDS } });
    let blocks = json!([{ "type": "tool_call", "id": "c1", "name": "use_tool", "input": input }]);
    let usage = json!({ "input_tokens": 1, "output_tokens": 1, "cost_usd": 0.0 });
    vec![
        ev(1, "model", json!({ "kind": "model_reply", "run": "r1", "step": 1, "blocks": blocks, "usage": usage, "served_model": "m", "stop": "tool_use" })),
        ev(
            2,
            "kernel",
            json!({ "kind": "intent", "run": "r1", "call_id": "c1", "step_id": "s1.0", "key": "c1", "tool": "relationship_note", "input": { "action": "add", "text": WORDS }, "issuer": "model" }),
        ),
        ev(
            3,
            "kernel",
            json!({ "kind": "tool_result", "run": "r1", "call_id": "c1", "key": "c1", "status": "done", "text": format!("Noted: {WORDS}"), "is_error": false, "label": { "untrusted": false, "private": true } }),
        ),
    ]
}

/// The developer view judged a reply's call by the name the model said: a
/// person-only tool called through `use_tool` came back whole to another
/// developer, its input in the reply and its result filed under `use_tool`,
/// while the product timeline hid them.
#[test]
fn a_person_only_tool_called_through_use_tool_is_redacted_in_the_dev_view() {
    let events = noted_through_use_tool();
    let calls = call_tools(&events);
    assert_eq!(calls.get("c1").map(|c| c.shown.as_str()), Some("relationship_note"));
    for e in &events {
        let mut body = serde_json::to_value(&e.ev).unwrap();
        redact_event_body(&mut body, &calls);
        assert!(!body.to_string().contains(WORDS), "the log shows another developer {body}");
    }
    let Ev::ModelReply(reply) = &events[0].ev else { panic!("no reply") };
    let shown = shown_call(&reply.blocks[0], true).unwrap_or_default();
    assert_eq!((&shown["tool"], &shown["input"]), (&json!("relationship_note"), &json!(crate::tools::REDACTED_CALL)), "the inspector shows {shown}");
    let own = shown_call(&reply.blocks[0], false).unwrap_or_default();
    assert_eq!(own["input"]["text"], WORDS, "its person does not see their own words");
}

/// A call that names no tool is listed as what it called, with nothing of a
/// tool's to hide.
#[test]
fn a_call_that_names_no_tool_is_listed_as_what_it_called() {
    let b = magnus_adapter_proto::Block::ToolCall { id: "c2".into(), name: "browser".into(), input: json!({ "action": "fly" }) };
    let shown = shown_call(&b, true).unwrap_or_default();
    assert_eq!((&shown["tool"], &shown["input"]), (&json!("browser"), &Value::Null));
}
