//! A person's artifacts over HTTP, for the app: listed, read, written on a
//! base version, deleted by its owner, and made into a Word file. Nobody
//! reaches one that is neither theirs nor shared with them.
use super::store::Write;
use super::{Kind, Wrote};
use crate::api::err;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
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
        .route("/v1/artifacts/{id}/docx", get(docx))
        .merge(super::exports::router())
}

/// An artifact as the app lists it, with whose it is when it was shared
/// with the person rather than made for them.
fn listed(k: &Kernel, person: &str, a: &super::Artifact) -> serde_json::Value {
    let mut v = json!(a);
    if a.person != person {
        v["owner"] = json!(k.person(&a.person).map_or_else(|| a.person.clone(), |o| o.name));
    }
    v["shared"] = json!(!a.shared.is_empty());
    v
}

/// The artifact as a Word document, made here from its text.
async fn docx(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    let Some((title, text)) = k.read(|s| s.artifact(&p.id, &id).map(|a| (a.title.clone(), a.text.clone()))) else { return err(StatusCode::NOT_FOUND, NONE) };
    let name = super::tool::file_name(&title, "docx");
    let disposition = format!("attachment; filename=\"{name}\"");
    ([(header::CONTENT_TYPE, super::ooxml::DOCX_TYPE.to_string()), (header::CONTENT_DISPOSITION, disposition)], super::ooxml::docx(&title, &text)).into_response()
}

const NONE: &str = "no such artifact";

async fn list(State(k): K, Caller(p): Caller) -> Response {
    let artifacts = k.read(|s| s.artifacts_of(&p.id).into_iter().map(|a| listed(&k, &p.id, a)).collect::<Vec<_>>());
    Json(json!({ "artifacts": artifacts })).into_response()
}

async fn one(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    match k.read(|s| s.artifact(&p.id, &id).cloned()) {
        Some(a) => Json(json!({ "artifact": listed(&k, &p.id, &a), "text": a.text, "versions": a.versions })).into_response(),
        None => err(StatusCode::NOT_FOUND, NONE),
    }
}

/// The text of one version, from its event.
async fn version(State(k): K, Caller(p): Caller, Path((id, n)): Path<(String, u32)>) -> Response {
    let Some(seq) = k.read(|s| s.artifact(&p.id, &id).and_then(|a| a.versions.iter().find(|m| m.number == n).map(|m| m.seq))) else {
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
