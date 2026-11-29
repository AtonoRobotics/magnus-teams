//! Sharing a personal project in place (2026-11-28-sharing-in-place): it
//! becomes a shared project with its name, instructions and files, and the
//! people the person picked as members; from then on it is that one
//! (`Ev::ProjectShared`), not a copy beside it. Its files move into the
//! shared project and stay in the person's Files. Its chats from before stay
//! in the person's own store (2026-11-13-one-chat-store-not-yet): they are
//! still theirs alone, shown with the shared project, and new chats and
//! files go to the shared one. Sharing it again is the same shared project;
//! `into` makes an older shared project of the person's the one it became.

use super::agent::volume_dir;
use super::routes::{membership, send, FIRST_CHANNEL};
use super::{fit_name, Change, File, Role};
use crate::api::who;
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/projects/{id}/share", post(share))
}

#[derive(Deserialize)]
struct Share {
    #[serde(default)]
    people: Vec<String>,
    /// A shared project the person owns that this one becomes, in place of
    /// a new one: one shared before as a copy.
    #[serde(default)]
    into: Option<String>,
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

async fn share(State(k): K, h: HeaderMap, Path(id): Path<String>, Json(b): Json<Share>) -> ApiResult {
    let p = who(&k, &h).await?;
    if crate::people::rights(&p).held_to_guest_limits() {
        return refuse(StatusCode::FORBIDDEN, "guests cannot create a shared project");
    }
    let Some(project) = k.read(|s| s.library.projects().get(&id).filter(|x| x.person == p.id).cloned()) else {
        return refuse(StatusCode::NOT_FOUND, "no such project");
    };
    if let Some(missing) = b.people.iter().find(|who| k.person(who).is_none()) {
        return refuse(StatusCode::NOT_FOUND, format!("no such person: {missing}"));
    }
    let ws = match (k.read(|s| s.shared_as(&id)), b.into) {
        (Some(ws), _) => ws,
        (None, Some(ws)) => {
            if k.read(|s| s.shared.workspace(&ws).and_then(|w| w.members.get(&p.id)).copied()) != Some(Role::Owner) {
                return refuse(StatusCode::NOT_FOUND, "no such shared project of yours");
            }
            ws
        }
        (None, None) => {
            let ws = new_id();
            send(&k, &p, Change::Created { workspace: ws.clone(), name: project.name.clone(), owner: p.id.clone() }).await?;
            send(&k, &p, Change::Channel { workspace: ws.clone(), channel: new_id(), name: FIRST_CHANNEL.into() }).await?;
            ws
        }
    };
    let had = k.read(|s| s.shared.workspace(&ws).and_then(|w| w.instructions.clone())).filter(|t| !t.trim().is_empty());
    if let (None, Some(text)) = (had, project.instructions.clone().filter(|t| !t.trim().is_empty())) {
        send(&k, &p, Change::Instructions { workspace: ws.clone(), text: Some(text), by: p.id.clone() }).await?;
    }
    move_files(&k, &p, &id, &ws).await?;
    let mine = k.read(|s| s.shared.workspace(&ws).and_then(|w| w.members.get(&p.id)).copied()).unwrap_or(Role::Owner);
    for person in b.people.iter().filter(|who| **who != p.id) {
        if k.read(|s| s.shared.workspace(&ws).is_some_and(|w| !w.members.contains_key(person.as_str()))) {
            membership(&k, &p, mine, &ws, person, Some(Role::Member)).await?;
        }
    }
    if project.shared_as.as_deref() != Some(ws.as_str()) {
        let shared = Ev::ProjectShared { id: id.clone(), person: p.id.clone(), workspace: ws.clone() };
        k.emit(&format!("person:{}", p.id), shared).await?;
    }
    Ok(Json(json!({ "workspace": ws })).into_response())
}

/// The project's files go into the shared project, beside any of the same
/// name already there, and out of the personal project into the person's
/// Files, where they stay.
async fn move_files(k: &Kernel, p: &crate::config::Person, id: &str, ws: &str) -> anyhow::Result<()> {
    let files: Vec<crate::state::LibFile> = k.read(|s| s.library.files().values().filter(|f| f.person == p.id && s.project_of(&f.id).as_deref() == Some(id)).cloned().collect());
    let dir = volume_dir(k, ws);
    let actor = format!("person:{}", p.id);
    for f in files {
        if fit_name(&f.name) && !k.read(|s| s.shared.workspace(ws).is_some_and(|w| w.files.contains_key(&f.name))) {
            if let Some(bytes) = k.file_bytes(&f).await? {
                tokio::fs::create_dir_all(&dir).await?;
                tokio::fs::write(dir.join(&f.name), &bytes).await?;
                let file = File { name: f.name.clone(), size: bytes.len() as u64, by: p.id.clone(), coedit: false };
                k.emit(&actor, Ev::Shared(Change::File { workspace: ws.into(), file })).await?;
            }
        }
        k.emit(&actor, Ev::Moved { item: f.id.clone(), project: None }).await?;
    }
    Ok(())
}

type K = State<Arc<Kernel>>;
