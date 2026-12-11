//! HTTP API routes for compiling, saving, running, and inspecting workflows
//! and opt-in takeover workflow recording sessions. All resources are strictly
//! owner-isolated per authenticated caller (`Caller(p)`).

use super::ir::{bind_inputs, known_tools_for, validate_spec, WorkflowSpec};
use super::ledger::Change;
use super::recorder::RecordedInputStep;
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::extract::Caller;
use crate::grants::answered;
use crate::kernel::new_id;
use crate::start::{Origin, Start};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type K = State<Arc<crate::kernel::Kernel>>;

pub fn router() -> Router<Arc<crate::kernel::Kernel>> {
    Router::new()
        .route("/v1/workflows", get(list).post(save))
        .route("/v1/workflows/compile", post(compile))
        .route("/v1/workflows/{id}", get(one).delete(remove))
        .route("/v1/workflows/{id}/run", post(run_saved))
        .route("/v1/workflows/runs/{run_id}", get(run_status))
        .route("/v1/routines/{id}/run", post(run_routine))
        .route("/v1/computers/{id}/takeover/recording/start", post(recording_start))
        .route("/v1/computers/{id}/takeover/recording/step", post(recording_step))
        .route("/v1/computers/{id}/takeover/recording/stop", post(recording_stop))
}

#[derive(Deserialize)]
struct SaveWorkflowReq {
    #[serde(default)]
    id: Option<String>,
    spec: WorkflowSpec,
}

#[derive(Deserialize)]
struct CompileReq {
    spec: WorkflowSpec,
    #[serde(default)]
    inputs: Value,
}

#[derive(Deserialize, Default)]
struct RunWorkflowReq {
    #[serde(default)]
    inputs: Value,
}

#[derive(Deserialize, Default)]
struct StartRecordingReq {
    #[serde(default)]
    title: String,
}

#[derive(Deserialize, Default)]
struct StopRecordingReq {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    save: bool,
}

async fn list(State(k): K, Caller(p): Caller) -> ApiResult {
    let items: Vec<Value> = k.read(|s| {
        s.workflows
            .saved_of(&p.id)
            .into_iter()
            .map(|w| {
                let summary = w.spec.as_ref().and_then(|sp| validate_spec(sp, None).ok().map(|pl| pl.summary()));
                json!({
                    "id": w.id,
                    "version": w.version,
                    "title": w.title,
                    "source": w.source,
                    "updated_at": w.updated_at,
                    "summary": summary,
                })
            })
            .collect()
    });
    Ok(Json(json!({ "workflows": items })).into_response())
}

async fn compile(Caller(_p): Caller, Json(req): Json<CompileReq>) -> ApiResult {
    let known = known_tools_for(None);
    let plan = match validate_spec(&req.spec, Some(&known)) {
        Ok(p) => p,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
    };
    let bound = match bind_inputs(&req.spec, &req.inputs) {
        Ok(b) => b,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
    };
    Ok(Json(json!({
        "valid": true,
        "summary": plan.summary(),
        "referenced_connectors": plan.referenced_connectors,
        "bound_inputs": bound,
    }))
    .into_response())
}

async fn save(State(k): K, Caller(p): Caller, Json(req): Json<SaveWorkflowReq>) -> ApiResult {
    let known = known_tools_for(None);
    let plan = match validate_spec(&req.spec, Some(&known)) {
        Ok(p) => p,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
    };
    let (id, version) = if let Some(requested_id) = req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let existing_version = k.read(|s| s.workflows.saved.get(requested_id).map(|w| (w.person.clone(), w.version)));
        match existing_version {
            Some((owner, _)) if owner != p.id => return refuse(StatusCode::NOT_FOUND, "workflow not found"),
            Some((_, v)) => (requested_id.to_string(), v.saturating_add(1)),
            None => (requested_id.to_string(), 1),
        }
    } else {
        (new_id("wf"), 1)
    };
    let actor = format!("person:{}", p.id);
    k.emit(&actor, Ev::Workflow(Change::Saved { id: id.clone(), person: p.id.clone(), version, title: req.spec.name.clone(), spec: Some(req.spec), source: "api".into() })).await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "version": version, "summary": plan.summary() }))).into_response())
}

async fn one(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    let Some(saved) = k.read(|s| s.workflows.get_saved(&p.id, &id).cloned()) else {
        return refuse(StatusCode::NOT_FOUND, "workflow not found");
    };
    let summary = saved.spec.as_ref().and_then(|sp| validate_spec(sp, None).ok().map(|pl| pl.summary()));
    Ok(Json(json!({
        "id": saved.id,
        "version": saved.version,
        "title": saved.title,
        "source": saved.source,
        "updated_at": saved.updated_at,
        "summary": summary,
        "spec": saved.spec,
    }))
    .into_response())
}

async fn remove(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    if k.read(|s| s.workflows.get_saved(&p.id, &id).is_none()) {
        return refuse(StatusCode::NOT_FOUND, "workflow not found");
    }
    let actor = format!("person:{}", p.id);
    k.emit(&actor, Ev::Workflow(Change::Deleted { id, person: p.id.clone() })).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn run_saved(State(k): K, Caller(p): Caller, Path(id): Path<String>, body: Option<Json<RunWorkflowReq>>) -> ApiResult {
    let Some(saved) = k.read(|s| s.workflows.get_saved(&p.id, &id).cloned()) else {
        return refuse(StatusCode::NOT_FOUND, "workflow not found");
    };
    let Some(spec) = saved.spec else {
        return refuse(StatusCode::CONFLICT, "workflow specification is unavailable");
    };
    let inputs = body.map(|b| b.0.inputs).unwrap_or(Value::Null);
    start_workflow_run(&k, &p.id, &id, saved.version, spec, inputs).await
}

async fn run_routine(State(k): K, Caller(p): Caller, Path(id): Path<String>, body: Option<Json<RunWorkflowReq>>) -> ApiResult {
    let Some(routine) = crate::routines::by_id(&id) else {
        return refuse(StatusCode::NOT_FOUND, "routine not found");
    };
    let Some(spec) = routine.workflow.clone() else {
        return refuse(StatusCode::BAD_REQUEST, "routine does not declare a compiled workflow");
    };
    let inputs = body.map(|b| b.0.inputs).unwrap_or(Value::Null);
    start_workflow_run(&k, &p.id, &format!("routine:{}", routine.id), 1, spec, inputs).await
}

async fn start_workflow_run(k: &Arc<crate::kernel::Kernel>, person_id: &str, workflow_id: &str, version: u32, spec: WorkflowSpec, raw_inputs: Value) -> ApiResult {
    let known = known_tools_for(None);
    if let Err(why) = validate_spec(&spec, Some(&known)) {
        return refuse(StatusCode::BAD_REQUEST, why);
    }
    let bound = match bind_inputs(&spec, &raw_inputs) {
        Ok(b) => b,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
    };
    let title = spec.name.clone();
    let mut ready = match k.admit(Start::new(person_id, title.clone(), Origin::Request { by: person_id.to_string() })).await {
        Ok(r) => r,
        Err(why) => return refuse(StatusCode::CONFLICT, why.to_string()),
    };
    let actor = format!("person:{person_id}");
    ready.before(
        &actor,
        Ev::Workflow(Change::RunBound {
            run: ready.run.clone(),
            person: person_id.to_string(),
            workflow_id: workflow_id.to_string(),
            version,
            spec: Some(spec),
            inputs: Value::Object(bound),
        }),
    );
    let (task_id, run_id) = k.go(ready).await?;
    Ok((StatusCode::CREATED, Json(json!({ "task_id": task_id, "run_id": run_id, "workflow_id": workflow_id, "version": version }))).into_response())
}

async fn run_status(State(k): K, Caller(p): Caller, Path(run_id): Path<String>) -> ApiResult {
    let data = k.read(|s| {
        let wf = s.workflows.run_of(&p.id, &run_id)?;
        let status = s.runs.get(&run_id).map(|r| crate::api::status_str(r.status)).unwrap_or("unknown");
        Some(json!({
            "run_id": wf.run,
            "workflow_id": wf.workflow_id,
            "version": wf.version,
            "status": status,
            "completed": wf.completed,
            "failed": wf.failed,
            "output": wf.output,
            "steps": wf.steps,
        }))
    });
    let Some(payload) = data else {
        return refuse(StatusCode::NOT_FOUND, "workflow run not found");
    };
    Ok(Json(payload).into_response())
}

async fn recording_start(State(k): K, Caller(p): Caller, Path(id): Path<String>, body: Option<Json<StartRecordingReq>>) -> ApiResult {
    let comp = match k.opened_computer(&p, &id) {
        Ok(c) => c,
        Err(r) => return Ok(answered(Err(r))),
    };
    if comp.controller.as_deref() != Some(p.id.as_str()) {
        return refuse(StatusCode::CONFLICT, "start a takeover on this computer before recording a workflow");
    }
    let title = body.map(|b| b.0.title).unwrap_or_default();
    if let Err(why) = k.workflow_recorder.start(&id, &p.id, title) {
        return refuse(StatusCode::CONFLICT, why);
    }
    Ok((StatusCode::CREATED, Json(json!({ "recording": true, "computer_id": id }))).into_response())
}

async fn recording_step(State(k): K, Caller(p): Caller, Path(id): Path<String>, Json(step): Json<RecordedInputStep>) -> ApiResult {
    let comp = match k.opened_computer(&p, &id) {
        Ok(c) => c,
        Err(r) => return Ok(answered(Err(r))),
    };
    if comp.controller.as_deref() != Some(p.id.as_str()) {
        return refuse(StatusCode::CONFLICT, "takeover ended or belongs to another controller");
    }
    match k.workflow_recorder.record_step(&id, &p.id, step) {
        Ok((count, redacted)) => Ok(Json(json!({ "recorded_steps": count, "redacted": redacted })).into_response()),
        Err(why) => refuse(StatusCode::BAD_REQUEST, why),
    }
}

async fn recording_stop(State(k): K, Caller(p): Caller, Path(id): Path<String>, body: Option<Json<StopRecordingReq>>) -> ApiResult {
    let comp = match k.opened_computer(&p, &id) {
        Ok(c) => c,
        Err(r) => return Ok(answered(Err(r))),
    };
    if comp.controller.as_deref() != Some(p.id.as_str()) {
        return refuse(StatusCode::CONFLICT, "takeover ended or belongs to another controller");
    }
    let req = body.map(|b| b.0).unwrap_or_default();
    let compiled = match k.workflow_recorder.stop_and_compile(&id, &p.id, req.name, req.description) {
        Ok(c) => c,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
    };
    let mut workflow_id: Option<String> = None;
    if req.save {
        let new_wf_id = new_id("wf");
        let actor = format!("person:{}", p.id);
        k.emit(
            &actor,
            Ev::Workflow(Change::Saved {
                id: new_wf_id.clone(),
                person: p.id.clone(),
                version: 1,
                title: compiled.spec.name.clone(),
                spec: Some(compiled.spec.clone()),
                source: "takeover_recording".into(),
            }),
        )
        .await?;
        workflow_id = Some(new_wf_id);
    }
    Ok(Json(json!({
        "workflow_id": workflow_id,
        "spec": compiled.spec,
        "step_count": compiled.step_count,
        "execution_order": compiled.execution_order,
        "redacted_fields": compiled.redacted_fields,
    }))
    .into_response())
}
