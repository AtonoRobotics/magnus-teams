//! Admin › People › Shared projects. A Magnus admin supports the server,
//! not its projects: they see which shared projects there are and how many
//! people and conversations each has. They neither join, change nor delete
//! one, nor read anything in it: that is its owner's to do, from the
//! project's own settings.
use crate::kernel::Kernel;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn routes() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/admin/workspaces", get(list))
}

/// Each shared project as a Magnus admin sees it: its name and counts. No
/// conversation, member or content.
async fn list(State(k): State<Arc<Kernel>>) -> Response {
    let workspaces: Vec<Value> = k.read(|s| s.shared.all().map(|w| json!({ "id": w.id, "name": w.name, "members": w.members.len(), "channels": w.channels.len() })).collect());
    Json(json!({ "workspaces": workspaces })).into_response()
}
