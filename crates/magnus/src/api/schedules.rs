//! Schedule HTTP endpoints (split out of `api/work.rs`).

use super::work::task_row;
use super::{controlled, internal, not_modified, seq_etag, with_etag, K};
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::extract::{Body, Caller};
use crate::kernel::new_id;
use crate::state::Run;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};

pub(super) async fn schedules(State(k): K, Caller(p): Caller, h: HeaderMap) -> ApiResult {
    let etag = seq_etag(&k, &p.id);
    if let Some(r) = not_modified(&h, &etag) {
        return Ok(r);
    }
    let words = k.person_words(&p.id).await?;
    let list: Vec<Value> = k.read(|s| {
        let mut by_schedule: std::collections::HashMap<&str, Vec<(&crate::state::Task, &Run)>> = std::collections::HashMap::new();
        for t in s.tasks.values() {
            if let (Some(sid), Some(r)) = (t.schedule.as_deref(), s.runs.get(&t.run_id)) {
                by_schedule.entry(sid).or_default().push((t, r));
            }
        }
        s.arrangements
            .schedules_of(&p.id)
            .map(|x| {
                // Its runs, newest first; the last result is the newest that ended.
                let mut runs = by_schedule.remove(x.id.as_str()).unwrap_or_default();
                runs.sort_by_key(|a| std::cmp::Reverse(a.0.created_at));
                let rows: Vec<Value> = runs.iter().map(|(t, r)| task_row(&k, s, &p, t, r, &words)).collect();
                // Every firing shows: the newest task whatever its state, and firings that could not start one.
                let last = rows.first().cloned();
                let failures: Vec<Value> = x.failures.iter().rev().map(|(at, why)| json!({ "at": at, "error": why })).collect();
                let last_failed = x
                    .failures
                    .last()
                    .filter(|(at, _)| rows.first().and_then(|r| r["created_at"].as_str()).and_then(|c| chrono::DateTime::parse_from_rfc3339(c).ok()).is_none_or(|c| c < *at))
                    .map(|(at, why)| json!({ "at": at, "error": why }));
                let title = words.title(x.seq).unwrap_or_else(|| words.text(x.seq).to_string());
                let is_system = x.system || crate::outcomes::is_heartbeat_text(Some(&title), words.text(x.seq));
                json!({
                    "id": x.id, "person": x.person, "text": words.text(x.seq), "title": title, "system": is_system,
                    "every_minutes": x.every_minutes, "daily_at": x.daily_at, "next": x.next_due(), "last_fired": x.last_fired,
                    "until": x.until, "max_runs": x.max_runs, "started": x.started, "paused": x.paused, "paused_on": x.paused_on, "ended": x.ended,
                    // Each run's limit: the server's per-task budget.
                    "budget": k.cfg.budget,
                    "skipped": x.skipped.as_ref().map(|(at, task, why)| json!({ "at": at, "task": task, "why": why })),
                    "last": last, "last_failed": last_failed, "failures": failures, "runs": rows,
                    "allowed_accounts": s.arrangements.allowed_accounts(&x.id),
                    "workflow_id": s.workflows.schedule_binding(&x.id).map(|b| b.workflow_id.clone()),
                    "project": s.project_of(&x.id).filter(|_| x.person == p.id).and_then(|id| s.library.projects().get(&id)).map(|p| json!({ "id": p.id, "name": p.name })),
                })
            })
            .collect()
    });
    Ok(with_etag(Json(json!({ "schedules": list })).into_response(), &etag))
}

/// Validate `allowed_accounts` (`["work"]`, `["primary"]`, `["google:work"]`, `["shopify:eu-store"]`).
pub(crate) fn parse_allowed_accounts(b: &Value) -> Result<Option<Vec<String>>, String> {
    let Some(raw) = b.get("allowed_accounts") else { return Ok(None) };
    if raw.is_null() {
        return Ok(Some(Vec::new()));
    }
    let Some(arr) = raw.as_array() else {
        return Err("allowed_accounts must be a list of account slot rules".into());
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return Err("each entry in allowed_accounts must be a non-empty string".into());
        };
        let normalized = match s.split_once(':') {
            Some((app, slot_part)) => {
                let app = app.trim().to_ascii_lowercase();
                if app.is_empty() || app.contains("__") || app.contains(':') {
                    return Err(format!("{s:?} is not a valid app:slot rule"));
                }
                let norm_slot = crate::connectors::AccountSlot::parse_opt(Some(slot_part))?.map_or_else(|| "primary".to_string(), |sl| sl.as_str().to_string());
                format!("{app}:{norm_slot}")
            }
            None => crate::connectors::AccountSlot::parse_opt(Some(s))?.map_or_else(|| "primary".to_string(), |sl| sl.as_str().to_string()),
        };
        if !out.contains(&normalized) {
            out.push(normalized);
        }
    }
    Ok(Some(out))
}

pub(super) async fn add_schedule(State(k): K, Caller(p): Caller, Body(b): Body<Value>) -> ApiResult {
    let text = b["text"].as_str().unwrap_or_default().trim().to_string();
    if text.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "the schedule has no task text");
    }
    let (every_minutes, daily_at) = match crate::cadence::rule_of(&b, k.cfg.schedules.min_every_minutes) {
        Ok(r) => r,
        Err(m) => return refuse(StatusCode::BAD_REQUEST, m),
    };
    let (until, max_runs) = match end_for(&b) {
        Ok(r) => r,
        Err(m) => return refuse(StatusCode::BAD_REQUEST, m),
    };
    let allowed_accounts = match parse_allowed_accounts(&b) {
        Ok(a) => a.unwrap_or_default(),
        Err(m) => return refuse(StatusCode::BAD_REQUEST, m),
    };
    let project = crate::library::chosen_project(&k, &p, &b)?;
    let title = b["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
    let system = b["system"].as_bool().unwrap_or(false) || crate::outcomes::is_heartbeat_text(title.as_deref(), &text);
    let workflow_binding = if let Some(raw_wf_id) = b.get("workflow_id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        let resolved = if let Some(rid) = raw_wf_id.strip_prefix("routine:") {
            crate::routines::by_id(rid).and_then(|r| r.workflow.clone())
        } else {
            k.read(|s| s.workflows.get_saved(&p.id, raw_wf_id).and_then(|w| w.spec.clone()))
        };
        let Some(spec) = resolved else {
            return refuse(StatusCode::NOT_FOUND, format!("workflow {raw_wf_id} not found"));
        };
        let raw_inputs = b.get("workflow_inputs").cloned().unwrap_or(Value::Null);
        let bound = match crate::workflow::bind_inputs(&spec, &raw_inputs) {
            Ok(m) => m,
            Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
        };
        Some((raw_wf_id.to_string(), Value::Object(bound)))
    } else {
        None
    };
    let id = new_id("sched");
    let actor = format!("person:{}", p.id);
    if let Err(e) = k
        .emit(
            &actor,
            Ev::ScheduleSet {
                id: id.clone(),
                person: p.id.clone(),
                text,
                every_minutes,
                daily_at,
                budget: None,
                card: None,
                label: None,
                title,
                until,
                max_runs,
                scope: None,
                // Set up in settings, outside a conversation: no chat thread.
                thread: None,
                quarantine_schema: None,
                system,
            },
        )
        .await
    {
        return Ok(internal(e));
    }
    if let Some((workflow_id, inputs)) = workflow_binding.as_ref() {
        k.emit(
            &actor,
            Ev::Workflow(crate::workflow::Change::ScheduleBound { schedule_id: id.clone(), person: p.id.clone(), workflow_id: workflow_id.clone(), inputs: inputs.clone() }),
        )
        .await?;
    }
    if !allowed_accounts.is_empty() {
        k.emit(&actor, Ev::ScheduleAccountsSet(crate::events::ScheduleAccountsSetPayload { id: id.clone(), allowed_accounts: allowed_accounts.clone() })).await?;
    }
    if project.is_some() {
        k.emit(&actor, Ev::Moved { item: id.clone(), project }).await?;
    }
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "system": system, "allowed_accounts": allowed_accounts, "workflow_id": workflow_binding.map(|(w, _)| w) }))).into_response())
}

/// Start a paused schedule again: failures count afresh, and the next run
/// is due one interval from now.
pub(super) async fn resume_schedule(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    Ok(match controlled(k.resume_schedule(&p, &id, None).await.map(|_| Value::Null)) {
        r if r.status() == StatusCode::OK => StatusCode::NO_CONTENT.into_response(),
        r => r,
    })
}

/// Pause: no more runs until it is resumed.
pub(super) async fn pause_schedule(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    Ok(match controlled(k.pause_schedule(&p, &id, None).await.map(|_| Value::Null)) {
        r if r.status() == StatusCode::OK => StatusCode::NO_CONTENT.into_response(),
        r => r,
    })
}

/// Change when it runs and when it ends.
pub(super) async fn edit_schedule(State(k): K, Caller(p): Caller, Path(id): Path<String>, Body(b): Body<Value>) -> ApiResult {
    Ok(controlled(k.edit_schedule(&p, &id, &b, None).await))
}

/// Stop: no more runs, and one still going stops; the schedule stays, ended.
pub(super) async fn stop_schedule(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    Ok(controlled(k.stop_schedule(&p, &id).await))
}

/// Delete: the schedule is gone, and a run of it still going stops.
pub(super) async fn remove_schedule(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    // The report goes back with the status: what each stopped run had
    // done, and how many actually stopped (#263).
    Ok(controlled(k.cancel_schedule(&p, &id, None).await))
}

/// When a schedule ends: `until` (RFC 3339) and `max_runs`, either, both or
/// neither. A model that must fill every field sends "" or 0 for one it
/// does not mean.
pub(crate) fn end_for(b: &Value) -> Result<(Option<chrono::DateTime<chrono::Utc>>, Option<u32>), String> {
    let until = match b["until"].as_str().map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => Some(chrono::DateTime::parse_from_rfc3339(u).map_err(|e| format!("until is not an RFC 3339 time ({e})"))?.with_timezone(&chrono::Utc)),
        None => None,
    };
    if until.is_some_and(|u| u <= chrono::Utc::now()) {
        return Err("until is already past".into());
    }
    let max_runs = b["max_runs"].as_u64().filter(|m| *m > 0).map(|m| u32::try_from(m).unwrap_or(u32::MAX));
    Ok((until, max_runs))
}
