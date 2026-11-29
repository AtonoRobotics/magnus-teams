//! Who is in a shared project. Its owner is the one who shared it; anyone
//! in it adds people the server knows, the owner alone removes someone
//! else, and anyone leaves on their own. The owner hands ownership on to a
//! member, and becomes a member themselves, before they leave; a project
//! with nobody to hand it to is deleted instead (the owner, 2026-11-29:
//! "Owner can assign project owner to another user if they leave it").
use super::caller::{at, Member};
use super::routes::K;
use super::{Change, Role, Workspace};
use crate::api_error::ApiResult;
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::Result;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::Arc;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/workspaces/{ws}/people", get(candidates))
}

/// Why `by`, whose role here is `mine`, may not make `person`'s role `to`
/// (`None` removes them), or nothing when they may. A server admin acts as
/// an owner would. Whether `by` may change other people at all is the
/// route's to say; this is what holds whoever asks.
pub(crate) fn refuse(w: &Workspace, by: &str, mine: Role, person: &str, to: Option<Role>) -> Option<&'static str> {
    let now = w.members.get(person).copied();
    if to == Some(Role::Owner) && now != Some(Role::Owner) {
        if mine < Role::Owner {
            return Some("only the owner hands the shared project on");
        }
        if now.is_none_or(|r| r < Role::Member) {
            return Some("hand the shared project to a member of it, not a guest or someone outside it");
        }
    }
    if to.is_some_and(|r| r > mine) {
        return Some("you cannot give a role above your own");
    }
    if person != by && now.is_some_and(|r| r > mine) {
        return Some("you cannot change someone whose role is above yours");
    }
    // Peers add each other; lowering or removing someone else is the owner's.
    if person != by && mine < Role::Owner && now.is_some_and(|r| to.is_none_or(|t| t < r)) {
        return Some("only the owner lowers someone else's role or removes them");
    }
    let owners = w.members.values().filter(|r| **r == Role::Owner).count();
    if now == Some(Role::Owner) && to != Some(Role::Owner) && owners <= 1 {
        return Some("a shared project keeps an owner: hand it to a member first, or delete it");
    }
    None
}

impl Kernel {
    /// Give `person` a role in the workspace, or take them out of it
    /// (`None`). Taken out, they lose it at once: their running work there
    /// stops, and what was held back for them leaves the workspace for their
    /// own library (their personal space is untouched). What they wrote stays.
    pub(crate) async fn set_workspace_role(&self, actor: &str, ws: &str, person: &str, to: Option<Role>) -> Result<()> {
        let Some(role) = to else {
            // A shared-chat ask runs as a plain run with a whisper (`reply_in_room`).
            let running: Vec<String> = self.read(|s| s.shared.whispers_owned_by(ws, person).into_iter().map(|w| w.task.clone()).collect());
            self.keep_held(actor, ws, person).await;
            self.emit(actor, Ev::Shared(Change::Removed { workspace: ws.to_string(), person: person.to_string() })).await?;
            self.end_shared_tasks(actor, &running).await;
            self.remove_held(ws, person).await;
            return Ok(());
        };
        self.emit(actor, Ev::Shared(Change::Member { workspace: ws.to_string(), person: person.to_string(), role })).await?;
        Ok(())
    }

    /// Everyone the server keeps, with their names.
    pub(crate) fn named_people(&self) -> Vec<(String, String)> {
        self.people().all().into_iter().map(|p| (p.id, p.name)).collect()
    }
}

/// The people on this server who are not in the shared project yet, for any
/// collaborator to add: names only, never their addresses.
async fn candidates(State(k): K, _: Member<at::Member>, Path(ws): Path<String>) -> ApiResult {
    let inside: BTreeSet<String> = k.read(|s| s.shared.workspace(&ws).map(|w| w.members.keys().cloned().collect()).unwrap_or_default());
    let out: Vec<Value> = k
        .named_people()
        .into_iter()
        .filter(|(id, _)| !inside.contains(id))
        .map(|(id, name)| json!({ "id": id, "name": if name.is_empty() { id.clone() } else { name } }))
        .collect();
    Ok(Json(out).into_response())
}
