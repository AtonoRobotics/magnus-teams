//! What a shared project's members show each other: the apps each has
//! connected (names only, never credentials or data) and the avatar each
//! chose in an older release (nothing sets one now).

use super::caller::{at, Member};
use super::routes::K;
use crate::api_error::ApiResult;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/workspaces/{ws}/capabilities", get(workspace_capabilities))
}

/// Returns each workspace member's advertised app names and `ProfileAvatar`,
/// never credentials or data. An app its person hid in an older release
/// (`AppVisibilitySet`) stays hidden, though nothing sets one now.
async fn workspace_capabilities(State(k): K, Member { .. }: Member<at::Guest>, Path(ws): Path<String>) -> ApiResult {
    let members: Vec<String> = k.read(|s| s.shared.workspace(&ws).map(|w| w.members.keys().cloned().collect()).unwrap_or_default());
    let connectors: Vec<_> = k.connectors().into_iter().filter(|c| c.owner.is_none()).collect();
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
