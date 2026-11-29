//! What a shared project's members show each other: the apps each has
//! connected (names only, never credentials or data) and their avatar.

use super::caller::{at, Member};
use super::routes::K;
use crate::api::who;
use crate::api_error::ApiResult;
use crate::events::{Ev, ProfileAvatar, TeamMissionEvent};
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/workspaces/{ws}/capabilities", get(workspace_capabilities)).route("/v1/profile/avatar", put(set_avatar))
}

/// Returns each workspace member's advertised app names and `ProfileAvatar`,
/// never credentials or data. An app its person hid in an older release
/// (`AppVisibilitySet`) stays hidden, though nothing sets one now.
async fn workspace_capabilities(State(k): K, Member { .. }: Member<at::Guest>, Path(ws): Path<String>) -> ApiResult {
    let members: Vec<String> = k.read(|s| s.team.workspace(&ws).map(|w| w.members.keys().cloned().collect()).unwrap_or_default());
    let connectors = k.connectors();
    let out: Vec<Value> = members
        .into_iter()
        .map(|person| {
            let name = k.person(&person).map(|p| p.name).unwrap_or_else(|| person.clone());
            let avatar = k.read(|s| s.missions.avatar_of(&person));
            let apps: Vec<Value> = connectors
                .iter()
                .filter(|c| k.connected(c, &person) && !k.lapsed(c, &person) && !k.read(|s| s.missions.is_app_hidden(&person, &c.name)))
                .map(|c| json!({ "name": c.name, "title": c.title.clone().unwrap_or_else(|| crate::connectors::title(&c.name)) }))
                .collect();
            json!({ "id": person, "name": name, "avatar": avatar, "apps": apps })
        })
        .collect();
    Ok(Json(out).into_response())
}

async fn set_avatar(State(k): K, h: HeaderMap, Json(avatar): Json<ProfileAvatar>) -> ApiResult {
    let p = who(&k, &h).await?;
    let actor = format!("person:{}", p.id);
    k.emit(&actor, Ev::TeamMission(TeamMissionEvent::AvatarSet { person: p.id.clone(), avatar: avatar.clone() }))
        .await
        .map_err(|e| Box::new(crate::api::err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}"))))?;
    Ok(Json(json!({ "avatar": avatar })).into_response())
}
