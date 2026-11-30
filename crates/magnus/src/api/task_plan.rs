//! The person edits a task's plan on its page
//! (decisions/2026-11-30-a-task-page-to-steer-from.md). Their plan becomes
//! the task's plan, a new version, as the agent's own `task_plan` does, and
//! the agent is told, as a steer is: it follows the person's plan from its
//! next step, keeping it current with `task_plan`.

use super::K;
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::extract::{Body, Caller};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};

/// What the agent is told: the plan as the person left it, each unit on a line.
fn told(plan: &Value, version: u32) -> String {
    let units: Vec<String> = plan["units"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| {
            let status = u["status"].as_str().unwrap_or("pending");
            let done_when = u["done_when"].as_str().map(|d| format!(" (done when {d})")).unwrap_or_default();
            format!("- {} [{status}] {}{done_when}", u["id"].as_str().unwrap_or_default(), u["goal"].as_str().unwrap_or_default().trim())
        })
        .collect();
    format!(
        "The person edited this task's plan (now version {version}). Follow it from your next step: do the units not done, in order, and drop nothing they kept. Keep it current with task_plan as you work.\n{}",
        units.join("\n")
    )
}

/// The plan's units as the person may set them: id, goal, status and when
/// it is done, and nothing else.
fn cleaned(b: &Value) -> Value {
    let units: Vec<Value> = b["units"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|u| {
            let mut c = json!({ "id": u["id"], "goal": u["goal"].as_str().map(str::trim) });
            if let Some(st) = u["status"].as_str() {
                c["status"] = json!(st);
            }
            if let Some(d) = u["done_when"].as_str().map(str::trim).filter(|d| !d.is_empty()) {
                c["done_when"] = json!(d);
            }
            c
        })
        .collect();
    let mut plan = json!({ "units": units });
    if let Some(t) = b["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) {
        plan["title"] = json!(t);
    }
    plan
}

pub(super) async fn edit_plan(State(k): K, Caller(p): Caller, Path(id): Path<String>, Body(b): Body<Value>) -> ApiResult {
    let Some((task, run)) = k.read(|s| s.tasks.get(&id).and_then(|t| s.runs.get(&t.run_id).map(|r| (t.clone(), r.clone())))) else {
        return refuse(StatusCode::NOT_FOUND, "no such task");
    };
    if task.person != p.id {
        return refuse(StatusCode::NOT_FOUND, "no such task");
    }
    if run.status.terminal() {
        return refuse(StatusCode::CONFLICT, "the task has already ended");
    }
    // An edit made on an older version would undo what came since.
    if b["version"].as_u64().is_some_and(|v| v != u64::from(run.plan_version)) {
        return refuse(StatusCode::CONFLICT, "the plan changed since you opened it; look again");
    }
    let plan = cleaned(&b);
    if let Err(why) = crate::run::validate_plan(&plan) {
        return refuse(StatusCode::BAD_REQUEST, format!("the plan was not saved: {why}"));
    }
    let version = run.plan_version + 1;
    let step = run.replies.len() as u32;
    let actor = format!("person:{}", p.id);
    k.emit_all(vec![
        (actor.as_str(), Ev::Plan { run: run.id.clone(), version, plan: plan.clone() }),
        (actor.as_str(), Ev::Notice { run: run.id.clone(), step, text: told(&plan, version) }),
    ])
    .await?;
    if run.status == crate::state::Status::Running {
        k.wake(&run.id);
    }
    Ok(Json(json!({ "ok": true, "version": version })).into_response())
}
