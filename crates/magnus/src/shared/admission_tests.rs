//! One rule for what a run is offered and what its call may do
//! (2026-11-14-one-admission), read through the server: every kind of run
//! is offered a tool exactly when the boundary's policy stage admits it,
//! and a chat turn's task record call is refused rather than carried out.

use crate::admin_app::tests::server_with;
use crate::run::admission::Refusal;
use axum::Router;
use serde_json::{json, Value};

fn config() -> Value {
    json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 7, "max_actions": 9, "max_usd": 3.0 }, "verifier": false, "instructions": "", "harness": "" })
}

fn denied(r: Result<(), Refusal>) -> String {
    match r {
        Err(Refusal::Denied { why, .. }) => why,
        other => panic!("not denied: {other:?}"),
    }
}

/// For a run of every kind the server starts, the tools offered are
/// exactly the tools of its catalog that the boundary's policy stage
/// admits, in the catalog's order, each kind of work with several actions
/// as one tool of the actions admitted (`actions::merge`).
#[tokio::test(flavor = "multi_thread")]
async fn a_run_is_offered_a_tool_exactly_when_its_call_would_be_admitted() {
    let s = server_with("", |_| Router::new()).await;
    let emit = |actor: &'static str, e: Value| {
        let k = s.k.clone();
        async move { k.emit(actor, serde_json::from_value(e).unwrap()).await.unwrap() }
    };
    let created =
        |task: &str, chat: Value| json!({ "kind": "task_created", "task": task, "run": format!("r_{task}"), "person": "sam", "text": "x", "config": config(), "chat": chat });
    emit("person:sam", created("turn", json!({ "thread": "th", "turn": true }))).await;
    emit("person:sam", created("plain", Value::Null)).await;
    emit("schedule:sc1", created("sched", json!({ "thread": "schedule-sc1", "turn": false }))).await;
    emit("review", created("review", Value::Null)).await;
    emit("kernel", json!({ "kind": "sub_agent", "child": "r_child", "parent": "r_plain", "tools": ["web_fetch", "memory_search"] })).await;
    emit("run:r_plain", created("child", Value::Null)).await;
    for id in ["r_turn", "r_plain", "r_sched", "r_review", "r_child"] {
        let run = s.k.read(|st| st.runs.get(id).cloned()).unwrap();
        let catalog = s.k.tool_catalog(&run, true).await;
        let offered: Vec<String> = s.k.every_tool_for(&run).await.into_iter().map(|t| t.name).collect();
        let admitted: Vec<_> = catalog.into_iter().filter(|t| s.k.admits(&run, &t.name).is_ok()).collect();
        let admitted: Vec<String> = crate::tool_registry::actions::merge(admitted).into_iter().map(|t| t.name).collect();
        assert_eq!(offered, admitted, "{id}: offered is not what the boundary admits");
        assert!(!offered.is_empty(), "{id} was offered nothing");
    }
    let sched = s.k.read(|st| st.runs["r_sched"].clone());
    assert!(denied(s.k.admits(&sched, "create_schedule")).contains("breed"), "a scheduled run may set up a schedule");
    let child = s.k.read(|st| st.runs["r_child"].clone());
    // A record, or a tool whose actions are all records (`artifact`).
    let records = &*crate::tools::RECORDS;
    let record = |n: &str| records.contains(&n) || crate::tool_registry::actions::merged(n).is_some_and(|m| m.actions.iter().all(|(_, t)| records.contains(t)));
    assert_eq!(s.k.every_tool_for(&child).await.into_iter().filter(|t| !record(&t.name)).count(), 2, "a sub-agent was offered more than it was given");
    s.done().await;
}

/// A task record call a chat turn makes is refused, not carried out: the
/// turn is not ended by a Done it was never offered.
#[tokio::test(flavor = "multi_thread")]
async fn a_chat_turns_record_call_is_refused() {
    let s = server_with("", |_| Router::new()).await;
    let created = json!({ "kind": "task_created", "task": "turn", "run": "r_turn", "person": "sam", "text": "x", "config": config(), "chat": { "thread": "th", "turn": true } });
    s.k.emit("person:sam", serde_json::from_value(created).unwrap()).await.unwrap();
    let run = s.k.read(|st| st.runs["r_turn"].clone());
    let flow = s.k.record_call(&run, "c1", "s1", "task_complete", &json!({ "summary": "done", "deliverable": [] })).await.unwrap();
    assert!(matches!(flow, crate::run::Flow::Continue), "the record call ended the turn");
    let status = s.k.read(|st| st.runs[&run.id].status);
    assert_ne!(status, crate::state::Status::Completed, "a chat turn was completed by a record it was not offered");
    s.done().await;
}
