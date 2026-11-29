//! A team-agent run an older release left unfinished ends at boot, before
//! anything resumes it: nothing serves one now
//! (2026-11-28-team-run-code-removed). A person's own work is untouched.

use super::Change;
use crate::admin_app::tests::server_with;
use crate::events::Ev;
use crate::state::Status;
use axum::Router;
use serde_json::{json, Value};

fn created(task: &str) -> Value {
    let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 7, "max_actions": 9, "max_usd": 3.0 }, "verifier": false, "instructions": "", "harness": "" });
    json!({ "kind": "task_created", "task": task, "run": format!("r_{task}"), "person": "sam", "text": "x", "config": config })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_team_run_ends_at_boot_and_a_persons_own_does_not() {
    let s = server_with("", |_| Router::new()).await;
    for task in ["request", "own"] {
        s.k.emit("person:sam", serde_json::from_value(created(task)).unwrap()).await.unwrap();
    }
    let run = Change::Run {
        workspace: "w".into(),
        channel: "c".into(),
        thread: None,
        task: "request".into(),
        requester: "sam".into(),
        history: String::new(),
        sub: false,
        outside: false,
    };
    s.k.emit("kernel", Ev::Team(run)).await.unwrap();
    s.k.end_old_team_runs().await;
    let status = |r: &str| s.k.read(|st| st.runs[r].status);
    assert_eq!(status("r_request"), Status::Cancelled, "an old team run was left to resume");
    assert!(!status("r_own").terminal(), "a person's own run was ended with the team runs");
    s.done().await;
}
