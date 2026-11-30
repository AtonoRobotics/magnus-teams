//! The person edits a task's plan from its page (`task_plan.rs`).

use crate::admin_app::tests::{server_with, Server};
use crate::events::Ev;
use crate::kernel::NewRun;
use axum::Router;
use serde_json::json;

/// mo's task, paused before its first step, with the agent's plan, version 1.
async fn paused_task(s: &Server) -> (String, String) {
    let (task, run) = s.k.create_run("person:mo", "mo", "follow up with Edward".into(), vec![], NewRun::default()).await.unwrap();
    s.k.emit("person:mo", Ev::Suspended { run: run.clone(), reason: "paused_by_user".into(), item: None }).await.unwrap();
    let plan = json!({ "units": [{ "id": "u1", "goal": "Read the Nov 23 thread", "status": "active" }, { "id": "u2", "goal": "Draft the follow-up" }] });
    s.k.emit("model", Ev::Plan { run: run.clone(), version: 1, plan }).await.unwrap();
    (task, run)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_persons_plan_becomes_the_tasks_and_the_agent_is_told() {
    let s = server_with("", |_| Router::new()).await;
    let (task, run) = paused_task(&s).await;
    let mo = s.token("mo").await;
    let edited = json!({ "version": 1, "units": [
        { "id": "u1", "goal": "Read the Nov 23 thread", "status": "done" },
        { "id": "u2", "goal": "Draft the follow-up, copying Jazlyn", "done_when": "the draft is in Outlook" },
        { "id": "u3", "goal": "Ask Edward for a date", "extra": "dropped" }
    ] });
    let (status, body) = s.post(&mo, &format!("/v1/tasks/{task}/plan"), edited).await;
    assert_eq!((status, body["version"].clone()), (200, json!(2)), "{body}");
    let r = s.k.read(|st| st.runs[&run].clone());
    assert_eq!(r.plan_version, 2);
    let plan = r.plan.expect("the run has no plan");
    assert_eq!(plan["units"][1]["goal"], "Draft the follow-up, copying Jazlyn");
    assert_eq!(plan["units"][1]["done_when"], "the draft is in Outlook");
    assert!(plan["units"][2].get("extra").is_none(), "a field the person may not set was kept: {plan}");
    let told = r.notices.last().map(|n| n.2.clone()).unwrap_or_default();
    assert!(told.contains("edited this task's plan") && told.contains("- u3 [pending] Ask Edward for a date"), "the agent is not told the new plan: {told}");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plan_edit_is_refused_when_it_would_lose_work_or_is_not_theirs() {
    let s = server_with("", |_| Router::new()).await;
    let (task, run) = paused_task(&s).await;
    let (mo, sam) = (s.token("mo").await, s.token("sam").await);
    let path = format!("/v1/tasks/{task}/plan");
    let one = json!({ "units": [{ "id": "u1", "goal": "Something else" }] });
    assert_eq!(s.post(&sam, &path, one.clone()).await.0, 404, "someone else edited mo's plan");
    assert_eq!(s.post(&mo, &path, json!({ "units": [] })).await.0, 400, "an empty plan was saved");
    assert_eq!(s.post(&mo, &path, json!({ "units": [{ "id": "u1", "goal": " " }] })).await.0, 400, "a unit with no goal was saved");
    assert_eq!(s.post(&mo, &path, json!({ "version": 0, "units": [{ "id": "u1", "goal": "x" }] })).await.0, 409, "an edit of an older plan was saved");
    assert_eq!(s.k.read(|st| st.runs[&run].plan_version), 1, "a refused edit changed the plan");
    s.k.emit("person:mo", Ev::Cancelled { run: run.clone(), source: Some("button".into()), turn: None }).await.unwrap();
    assert_eq!(s.post(&mo, &path, one).await.0, 409, "an ended task's plan was edited");
    s.done().await;
}
