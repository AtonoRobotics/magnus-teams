//! HTTP routes and resolution entrypoints for staged drafts and actions,
//! including in-app Edit & Send (for both direct-input tools and provider-held
//! `NativeDraft` items) and feeding recurring edits into `edits_teach`.

use super::send::{self, Sent};
use super::{offered_scopes, Change, DestinationProvenance, GrantScope, Resolution, StageKind, StagedItem};
use crate::boundary::Action;
use crate::envelope::Destination;
use crate::events::Ev;
use crate::kernel::{new_id, Kernel};
use anyhow::Result;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// Snapshot of a staged message's effective recipient and content fields
/// (`shown.recipients` + `shown.content` overlaid with `input`).
fn effective_fields(item: &StagedItem) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(shown) = &item.shown {
        if let Some(rec) = shown.get("recipients").and_then(Value::as_object) {
            for (k, v) in rec {
                out.insert(k.clone(), v.clone());
            }
        }
        if let Some(cnt) = shown.get("content").and_then(Value::as_object) {
            for (k, v) in cnt {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    if let Some(inp) = item.input.as_object() {
        for (k, v) in inp {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn addr_list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
        Some(Value::String(s)) => s.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
        _ => Vec::new(),
    }
}

impl Kernel {
    /// Resolve a staged item (sent, discarded, edited, or reconciled after
    /// external Gmail/Outlook draft send/delete). Sent performs the staged
    /// action through the gate (`send::send_staged`), once.
    pub async fn resolve_staged(self: &Arc<Self>, id: &str, outcome: Resolution, by: &str, scope: Option<GrantScope>) -> Result<Value> {
        self.resolve_staged_with_edit(id, outcome, by, scope, None).await
    }

    /// Resolve a staged item, optionally applying user-edited fields before sending through the gate.
    pub async fn resolve_staged_with_edit(self: &Arc<Self>, id: &str, outcome: Resolution, by: &str, scope: Option<GrantScope>, edited_input: Option<Value>) -> Result<Value> {
        let Some(_one) = send::Claim::take(id) else {
            return Ok(json!({ "id": id, "outcome": Value::Null, "sent": false, "executed": false, "why": "it is being resolved already" }));
        };
        let mut item = self.read(|s| s.staged.get(id).cloned()).ok_or_else(|| anyhow::anyhow!("unknown staged item {id}"))?;
        if let Some(done) = item.resolution {
            return Ok(json!({ "id": id, "outcome": done, "sent": false, "executed": false, "why": "it was resolved already" }));
        }
        let should_send = matches!(outcome, Resolution::Sent | Resolution::Edited);
        if let Some(Value::Object(patch)) = edited_input.filter(|v| v.as_object().is_some_and(|o| !o.is_empty())) {
            let before_map = effective_fields(&item);
            let mut after_map = before_map.clone();
            for (k, v) in &patch {
                after_map.insert(k.clone(), v.clone());
            }
            let before_val = Value::Object(before_map);
            let after_val = Value::Object(after_map.clone());
            if by == format!("person:{}", item.person) {
                self.observe_edit(&item.person, &item.run, &item.id, &item.sentence, &before_val, &after_val).await;
            }
            let update_tool = format!("{}__update_draft", item.app);
            let native_draft = match &item.kind {
                StageKind::NativeDraft { draft_id: Some(d) } if should_send && crate::boundary::facts(self, &update_tool).is_some() => Some(d.clone()),
                _ => None,
            };
            if let Some(draft_id) = native_draft {
                let update_args = json!({
                    "draft_id": draft_id,
                    "to": addr_list(after_map.get("to")),
                    "cc": addr_list(after_map.get("cc")),
                    "bcc": addr_list(after_map.get("bcc")),
                    "subject": after_map.get("subject").and_then(Value::as_str).unwrap_or_default(),
                    "body": after_map.get("body").and_then(Value::as_str).unwrap_or_default(),
                });
                if let Err(why) = self.update_staged_draft(&mut item, &update_args, by).await? {
                    return Ok(json!({ "id": id, "outcome": Value::Null, "sent": false, "executed": false, "why": why }));
                }
            } else {
                if let Some(base) = item.input.as_object_mut() {
                    for (k, v) in patch {
                        base.insert(k, v);
                    }
                } else {
                    item.input = Value::Object(patch);
                }
                for addr in crate::tools::addresses_in(&item.input.to_string()) {
                    if !item.provenance.iter().any(|p| p.destination.eq_ignore_ascii_case(&addr)) {
                        item.provenance.push(DestinationProvenance { destination: addr, source: "Edited by you before sending".into() });
                    }
                }
                if outcome == Resolution::Edited {
                    let a = Action {
                        run: item.run.clone(),
                        call_id: item.id.clone(),
                        step_id: item.id.clone(),
                        tool: item.tool.clone(),
                        input: item.input.clone(),
                        issuer: crate::boundary::Issuer::Model,
                    };
                    item.hash = Some(crate::boundary::shown_hash(&a, None));
                }
            }
        }
        let mut grant_id = None;
        // A plan's Send is its approval: it goes at its time (`plan.rs`).
        if should_send && item.plan.as_ref().is_some_and(|p| p.approved_by.is_none()) {
            return Box::pin(self.approve_plan(&item, by, outcome == Resolution::Edited)).await;
        }
        if should_send {
            match self.send_staged(&item, by).await? {
                Sent::Done => {}
                Sent::Changed(again) => {
                    self.emit("kernel", Ev::Staged(Change::Resolved { id: id.to_string(), outcome: Resolution::Edited, by: by.to_string(), grant_id: None })).await?;
                    return Ok(
                        json!({ "id": id, "outcome": Resolution::Edited, "sent": false, "executed": false, "staged_again": again, "why": "where it goes changed since it was staged" }),
                    );
                }
                Sent::NotDone(why) => return Ok(json!({ "id": id, "outcome": Value::Null, "sent": false, "executed": false, "why": why })),
            }
            if let Some(sc) = scope.filter(|s| *s != GrantScope::Once) {
                let target_dests: Vec<String> = item
                    .provenance
                    .iter()
                    .filter_map(|p| {
                        let parsed = Destination::parse_for_app(&item.app, &p.destination)?;
                        match sc {
                            GrantScope::Recipient => Some(parsed.display()),
                            GrantScope::Domain => match parsed {
                                Destination::Email { domain, .. } => Some(format!("@{domain}")),
                                _ => None,
                            },
                            GrantScope::Once => None,
                        }
                    })
                    .collect();
                if !target_dests.is_empty() {
                    if let Ok(compiled) = crate::asks::always_rule(&item.person, &item.app, &item.tool, &target_dests) {
                        let rid = new_id("rule");
                        self.emit(
                            by,
                            Ev::Rule(crate::rules::Change::Proposed {
                                id: rid.clone(),
                                person: item.person.clone(),
                                words: Some(format!("Allow {} to {}", item.tool, target_dests.join(", "))),
                                compiled: Some(compiled),
                            }),
                        )
                        .await?;
                        self.emit(by, Ev::Rule(crate::rules::Change::Accepted { id: rid.clone() })).await?;
                        grant_id = Some(rid);
                    }
                }
            }
        }
        self.emit("kernel", Ev::Staged(Change::Resolved { id: id.to_string(), outcome, by: by.to_string(), grant_id: grant_id.clone() })).await?;
        Ok(json!({ "id": id, "outcome": outcome, "grant_id": grant_id, "sent": should_send, "executed": should_send }))
    }
}

#[derive(Deserialize)]
pub struct ResolveBody {
    pub outcome: Resolution,
    #[serde(default)]
    pub scope: Option<GrantScope>,
    #[serde(default)]
    pub edited_input: Option<Value>,
}

/// `GET /v1/staged`: open staged drafts/actions for the signed-in person,
/// rendered from server read-back with destination provenance and offered scope steps.
pub async fn list_route(
    axum::extract::State(k): axum::extract::State<Arc<Kernel>>,
    crate::extract::Caller(p): crate::extract::Caller,
    h: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let etag = crate::api::seq_etag(&k, &p.id);
    if let Some(r) = crate::api::not_modified(&h, &etag) {
        return r;
    }
    let items: Vec<Value> = k.read(|s| {
        s.staged
            .open_for(&p.id)
            .into_iter()
            .map(|item| {
                let dests: Vec<Destination> = item.provenance.iter().filter_map(|pr| Destination::parse_for_app(&item.app, &pr.destination)).collect();
                json!({
                    "id": item.id,
                    "run": item.run,
                    "task": item.task,
                    "tool": item.tool,
                    "app": item.app,
                    "app_title": item.app_title,
                    "account": item.account,
                    "kind": item.kind,
                    "sentence": item.sentence,
                    "input": item.input,
                    "shown": item.shown,
                    "provenance": item.provenance,
                    "offered_scopes": offered_scopes(&dests),
                    "created_at": item.created_at,
                    "plan": item.plan,
                })
            })
            .collect()
    });
    crate::api::with_etag(axum::Json(json!({ "items": items })).into_response(), &etag)
}

/// `POST /v1/staged/{id}`: send, discard, edit, or reconcile a staged item
/// belonging to the signed-in person, optionally recording a sticky scope grant.
pub async fn resolve_route(
    axum::extract::State(k): axum::extract::State<Arc<Kernel>>,
    crate::extract::Caller(p): crate::extract::Caller,
    axum::extract::Path(id): axum::extract::Path<String>,
    crate::extract::Body(body): crate::extract::Body<ResolveBody>,
) -> axum::response::Response {
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    let owner = k.read(|s| s.staged.get(&id).map(|i| (i.person.clone(), i.resolution.is_some())));
    match owner {
        None => return (StatusCode::NOT_FOUND, axum::Json(json!({ "error": "no such staged item" }))).into_response(),
        Some((who, _)) if who != p.id => return (StatusCode::FORBIDDEN, axum::Json(json!({ "error": "not your staged item" }))).into_response(),
        Some((_, true)) => return (StatusCode::CONFLICT, axum::Json(json!({ "error": "staged item already resolved" }))).into_response(),
        Some((_, false)) => {}
    }
    match k.resolve_staged_with_edit(&id, body.outcome, &format!("person:{}", p.id), body.scope, body.edited_input).await {
        Ok(v) => axum::Json(v).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, axum::Json(json!({ "error": e.to_string() }))).into_response(),
    }
}
