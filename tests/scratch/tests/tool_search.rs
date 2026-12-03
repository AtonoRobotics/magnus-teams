//! Tools searched across connectors, full schemas loaded on demand
//! (connectors spec, How the agent uses connectors). Past `LOAD_ALL` tools
//! across the person's connected apps, a run is offered none of them, only
//! `find_tools` and `use_tool`; what it finds comes back with its
//! definition, the run calls it through `use_tool`, and the call goes
//! through. The tool list never changes, so the provider's cache holds.
//! With fewer, every tool is offered as before, and `find_tools` is not.

use magnus_invariants::mcp::{ok, FakeMcp};
use magnus_invariants::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

/// The tool names a model call was offered.
fn offered(body: &Value) -> Vec<String> {
    body["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str().map(String::from)).collect()
}

async fn run_with(app_tools: usize) -> (Vec<Value>, FakeMcp) {
    let schema = json!({ "type": "object", "properties": {} });
    let mut b = FakeMcp::builder().tool("list_events", "List the events on the person's calendar.", schema.clone(), |_, _, _| ok(json!({ "events": [{ "title": "Standup" }] })));
    for i in 1..app_tools {
        b = b.tool(&format!("report_{i}"), &format!("Build sales report number {i}."), schema.clone(), |_, _, _| ok(json!({ "report": "done" })));
    }
    let ops = b.start().await;
    let seen: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(vec![]));
    let s = seen.clone();
    let m = FakeModel::start(script(move |c| {
        let s = s.clone();
        async move {
            s.lock().unwrap().push(c.body.clone());
            match c.turn() {
                0 => plan("list the events"),
                1 => tool("find_tools", json!({ "query": "calendar events" })),
                2 if app_tools > 40 => tool("use_tool", json!({ "name": "ops__list_events", "input": {} })),
                2 => tool("ops__list_events", json!({})),
                _ => complete("listed"),
            }
        }
    }))
    .await;
    let app = TestServer::start(Spec::default(), &m).await;
    let alice = app.api("alice");
    let (st, v) = alice.post("/v1/connectors", json!({ "name": "ops", "url": ops.url, "audience": "private", "label": "private+untrusted" })).await;
    assert!(st.is_success(), "{v}");
    let mut names = vec!["list_events".to_string()];
    names.extend((1..app_tools).map(|i| format!("report_{i}")));
    for t in &names {
        assert_eq!(alice.put(&format!("/v1/connectors/ops/tools/{t}"), json!({ "risk": "read" })).await.0, 204, "{t}");
    }
    let task = alice.submit("What is on my calendar?").await;
    alice.wait_status(&task, &["completed"]).await;
    let bodies = seen.lock().unwrap().clone();
    (bodies, ops)
}

#[tokio::test(flavor = "multi_thread")]
async fn past_the_limit_a_run_finds_tools_calls_them_through_use_tool_and_its_tool_list_stays() {
    let (bodies, ops) = run_with(45).await;
    // The run's own calls: those offered find_tools (other calls, such as a
    // check or a choice of reasoning, are offered other tools).
    let runs: Vec<&Value> = bodies.iter().filter(|b| offered(b).iter().any(|t| t == "find_tools")).collect();
    let first = offered(runs[0]);
    assert!(first.iter().any(|t| t == "use_tool"), "{first:?}");
    assert!(first.iter().all(|t| !t.starts_with("ops__")), "app tools were all offered past the limit: {first:?}");
    // What it found, as the model reads it: the tool with its definition.
    assert!(
        runs.iter().any(|b| {
            let m = b["messages"].to_string();
            m.contains("ops__list_events") && m.contains("input_schema")
        }),
        "find_tools did not give the calendar tool's definition"
    );
    // The tool list is the same at every step: finding changes nothing in it.
    assert!(runs.len() >= 3, "{} calls of the run", runs.len());
    for b in &runs {
        assert_eq!(b["tools"], runs[0]["tools"], "the tool list changed after a find");
    }
    assert_eq!(ops.calls_to("list_events").len(), 1, "the found tool's call through use_tool did not go through");
}

#[tokio::test(flavor = "multi_thread")]
async fn within_the_limit_every_tool_is_offered_and_there_is_nothing_to_find() {
    let (bodies, ops) = run_with(5).await;
    let first = offered(&bodies[1]);
    assert!(first.iter().any(|t| t == "ops__list_events") && first.iter().any(|t| t == "ops__report_4"), "{first:?}");
    // find_tools may still be offered, for the browser's and the computer's tools.
    assert_eq!(ops.calls_to("list_events").len(), 1);
}

/// A sub-agent limited to app tools its parent found is offered them from
/// its first step: it is not given `find_tools` to find them again
/// (production, 2026-11-30: a sub-agent given three Outlook tools said it
/// had none and gave up).
#[tokio::test(flavor = "multi_thread")]
async fn a_sub_agent_is_offered_the_app_tools_its_parent_named() {
    const CHILD: &str = "Read the calendar for the parent.";
    let schema = json!({ "type": "object", "properties": {} });
    let mut b = FakeMcp::builder().tool("list_events", "List the events on the person's calendar.", schema.clone(), |_, _, _| ok(json!({ "events": [{ "title": "Standup" }] })));
    for i in 1..45 {
        b = b.tool(&format!("report_{i}"), &format!("Build sales report number {i}."), schema.clone(), |_, _, _| ok(json!({ "report": "done" })));
    }
    let ops = b.start().await;
    let child_bodies: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(vec![]));
    let seen = child_bodies.clone();
    let m = FakeModel::start(script(move |c| {
        let seen = seen.clone();
        async move {
            let is_child = c.body["messages"].get(0).is_some_and(|m| m.to_string().contains(CHILD));
            if is_child {
                seen.lock().unwrap().push(c.body.clone());
                return match c.turn() {
                    0 => tool("ops__list_events", json!({})),
                    _ => complete("Standup is on the calendar."),
                };
            }
            match c.turn() {
                0 => plan("list the events"),
                1 => tool("find_tools", json!({ "query": "calendar events" })),
                2 => tool("start_sub_agent", json!({ "goal": CHILD, "tools": ["ops__list_events"] })),
                _ => complete("listed"),
            }
        }
    }))
    .await;
    let app = TestServer::start(Spec::default(), &m).await;
    let alice = app.api("alice");
    let (st, v) = alice.post("/v1/connectors", json!({ "name": "ops", "url": ops.url, "audience": "private", "label": "private+untrusted" })).await;
    assert!(st.is_success(), "{v}");
    let mut names = vec!["list_events".to_string()];
    names.extend((1..45).map(|i| format!("report_{i}")));
    for t in &names {
        assert_eq!(alice.put(&format!("/v1/connectors/ops/tools/{t}"), json!({ "risk": "read" })).await.0, 204, "{t}");
    }
    let task = alice.submit("What is on my calendar?").await;
    alice.wait_status(&task, &["completed"]).await;
    let bodies = child_bodies.lock().unwrap().clone();
    let first = bodies.first().map(offered).unwrap_or_default();
    assert!(first.iter().any(|t| t == "ops__list_events"), "the sub-agent was not offered the tool its parent named: {first:?}");
    assert!(first.iter().all(|t| !t.starts_with("ops__report_")), "the sub-agent was offered tools its parent did not name: {first:?}");
    assert_eq!(ops.calls_to("list_events").len(), 1, "the sub-agent's call did not go through");
}
