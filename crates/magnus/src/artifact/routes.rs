//! A person's artifacts over HTTP, for the app: listed, read, written on a
//! base version, and deleted. Nobody reaches anyone else's.
use super::store::Write;
use super::{Kind, Wrote};
use crate::api::err;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

type K = State<Arc<Kernel>>;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/artifacts", get(list).post(make))
        .route("/v1/artifacts/{id}", get(one).put(write).delete(remove))
        .route("/v1/artifacts/{id}/versions/{n}", get(version))
}

const NONE: &str = "no such artifact";

async fn list(State(k): K, Caller(p): Caller) -> Response {
    let artifacts = k.read(|s| s.artifacts.list(&p.id).into_iter().cloned().collect::<Vec<_>>());
    Json(json!({ "artifacts": artifacts })).into_response()
}

async fn one(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    match k.read(|s| s.artifacts.of(&p.id, &id).cloned()) {
        Some(a) => Json(json!({ "artifact": a, "text": a.text, "versions": a.versions })).into_response(),
        None => err(StatusCode::NOT_FOUND, NONE),
    }
}

/// The text of one version, from its event.
async fn version(State(k): K, Caller(p): Caller, Path((id, n)): Path<(String, u32)>) -> Response {
    let Some(seq) = k.read(|s| s.artifacts.of(&p.id, &id).and_then(|a| a.versions.iter().find(|m| m.number == n).map(|m| m.seq))) else {
        return err(StatusCode::NOT_FOUND, "no such version");
    };
    match k.artifact_text_at(seq).await {
        Ok(Some(text)) => Json(json!({ "version": n, "text": text })).into_response(),
        Ok(None) => err(StatusCode::GONE, "that version's text is gone"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Made {
    #[serde(default)]
    title: Option<String>,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    base: u32,
    #[serde(default)]
    title: Option<String>,
    text: String,
}

/// What a write came to, as the app is told it: a conflict is 409 with
/// both sides of each part, so the person decides from them.
fn answered(w: anyhow::Result<Wrote>) -> Response {
    match w {
        Ok(Wrote::Version { id, version, merged }) => Json(json!({ "id": id, "version": version, "merged": merged })).into_response(),
        Ok(Wrote::Conflicts { head, conflicts }) => (StatusCode::CONFLICT, Json(json!({ "error": "changed since", "head": head, "conflicts": conflicts }))).into_response(),
        Ok(Wrote::Missing) => err(StatusCode::NOT_FOUND, NONE),
        Ok(Wrote::Refused(why)) => err(StatusCode::BAD_REQUEST, why),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

async fn make(State(k): K, Caller(p): Caller, Json(b): Json<Made>) -> Response {
    answered(k.artifact_make(Write { person: &p.id, run: None, title: b.title.as_deref(), text: &b.text }, Kind::Doc).await)
}

async fn write(State(k): K, Caller(p): Caller, Path(id): Path<String>, Json(b): Json<Written>) -> Response {
    answered(k.artifact_edit(&id, b.base, Write { person: &p.id, run: None, title: b.title.as_deref(), text: &b.text }).await)
}

async fn remove(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    match k.artifact_delete(&p.id, &id).await {
        Ok(true) => {
            // The backups lose it after the answer: rewriting them takes
            // minutes on a server with weeks of them, and the person waited
            // on the page that long. One that fails is tried again hourly.
            tokio::spawn(async move {
                if let Err(e) = k.scrub_backups().await {
                    tracing::error!("taking a deleted artifact out of the backups: {e:#}");
                }
            });
            Json(json!({ "deleted": id })).into_response()
        }
        Ok(false) => err(StatusCode::NOT_FOUND, NONE),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}
