//! A call that names no tool (`tool_registry::Called::Unresolved`) is told
//! what its tool takes before admission and the boundary: it is no tool's
//! call, so nothing judges it by a class it does not have.

use crate::admin_app::tests::{server_with, Server};
use axum::Router;
use serde_json::{json, Value};
use std::time::Duration;

/// Longer than a run's first steps take.
const DRIVE_WAIT: Duration = Duration::from_secs(60);
/// The loop's futures are deep: the server runs its workers on stacks of
/// this size, and so do these tests.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn on_big_stacks(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().thread_stack_size(WORKER_STACK_BYTES).build().unwrap();
    rt.block_on(async { tokio::spawn(f).await.unwrap() })
}

async fn emit(s: &Server, actor: &str, e: Value) {
    s.k.emit(actor, serde_json::from_value(e).unwrap()).await.unwrap();
}

/// mo's task `ru`, which has read a page (untrusted and private) and whose
/// latest reply makes `calls`; it is driven until it stops.
async fn task_calling(s: &Server, calls: Value) {
    s.store().await.batch_execute(&crate::log::content_walls_sql("postgres")).await.unwrap();
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 9, "max_actions": 9, "max_usd": 4.0 }, "verifier": false, "instructions": "", "harness": "" });
    emit(s, "person:mo", json!({ "kind": "task_created", "task": "t_ru", "run": "ru", "person": "mo", "text": "Book the table.", "config": config })).await;
    let usage = json!({ "input_tokens": 1, "output_tokens": 1, "cost_usd": 0.0 });
    let read = json!([{ "type": "tool_call", "id": "r0", "name": "memory_search", "input": { "query": "table" } }]);
    emit(s, "model", json!({ "kind": "model_reply", "run": "ru", "step": 1, "blocks": read, "usage": usage, "served_model": "m", "stop": "tool_use" })).await;
    emit(s, "kernel", json!({ "kind": "intent", "run": "ru", "call_id": "r0", "step_id": "s1.0", "key": "r0", "tool": "memory_search", "input": {}, "issuer": "model" })).await;
    let label = json!({ "untrusted": true, "private": true });
    emit(s, "kernel", json!({ "kind": "tool_result", "run": "ru", "call_id": "r0", "key": "r0", "status": "done", "text": "a page", "is_error": false, "label": label })).await;
    emit(s, "model", json!({ "kind": "model_reply", "run": "ru", "step": 2, "blocks": calls, "usage": usage, "served_model": "m", "stop": "tool_use" })).await;
    let driver = tokio::spawn(s.k.clone().drive("ru"));
    let _ = tokio::time::timeout(DRIVE_WAIT, driver).await;
}

/// In a task, `their_computer` with an action it does not take was refused
/// as a chat tool ("their_computer is for chat"), and in a tainted run a
/// browser call with a bad action was refused as a page step from a made-up
/// address: each reached admission and the boundary as the tool of several
/// actions, with a stand-in class. Each is told what its tool takes.
#[test]
fn a_call_with_an_action_its_tool_does_not_take_is_told_what_it_takes() {
    on_big_stacks(async {
        let s = server_with("", |_| Router::new()).await;
        let calls = json!([
            { "type": "tool_call", "id": "c_mine", "name": "their_computer", "input": { "action": "fly" } },
            { "type": "tool_call", "id": "c_page", "name": "browser", "input": { "action": "open", "url": "https://made.up.example/" } },
            { "type": "tool_call", "id": "c_found", "name": "use_tool", "input": { "name": "browser", "input": {} } },
        ]);
        task_calling(&s, calls).await;
        let (results, decided, tainted) = s.k.read(|st| {
            let r = &st.runs["ru"];
            let results: Vec<(String, Option<(String, bool)>)> =
                ["c_mine", "c_page", "c_found"].iter().map(|c| (c.to_string(), r.results.get(*c).map(|x| (x.text.clone(), x.is_error)))).collect();
            let decided: Vec<String> = r.decisions.iter().filter(|d| d.call_id.starts_with("c_")).map(|d| format!("{} {} {}", d.call_id, d.stage, d.outcome)).collect();
            (results, decided, r.untrusted && r.private)
        });
        assert!(tainted, "the run did not read anything untrusted and private");
        let told = |id: &str| results.iter().find(|(c, _)| c == id).and_then(|(_, r)| r.clone()).unwrap_or_else(|| panic!("{id} has no answer: {results:?}"));
        let (mine, err) = told("c_mine");
        assert!(err && mine.starts_with("their_computer takes action, one of: read, write"), "{mine}");
        for id in ["c_page", "c_found"] {
            let (page, err) = told(id);
            assert!(err && page.starts_with("browser takes action, one of: navigate"), "{id}: {page}");
        }
        assert!(decided.is_empty(), "admission or the boundary judged a call that names no tool: {decided:?}");
        s.done().await;
    })
}
