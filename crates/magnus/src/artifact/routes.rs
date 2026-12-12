//! A person's artifacts over HTTP, for the app: listed, read, added from a
//! file, written on a base version, deleted by its owner, and downloaded as
//! the file they are. A Word document, spreadsheet or presentation goes to
//! the app as its parts, which it draws and edits, and comes back as them,
//! written into a new version of its file; a text file goes as its text,
//! and a PDF or image as its file. Nobody reaches one that is neither
//! theirs nor shared with them.
use super::ooxml::{self, Word};
use super::store::Write;
use super::{Body, Format, Kind, Wrote};
use crate::api::err;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

type K = State<Arc<Kernel>>;

/// The largest artifact the app sends: a document with several pictures,
/// each up to `media::MAX_IMAGE_BYTES`, as base64.
const MAX_BODY_BYTES: usize = 64 << 20;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/artifacts", get(list).post(make).layer(DefaultBodyLimit::max(MAX_BODY_BYTES)))
        .route("/v1/artifacts/{id}", get(one).put(write).delete(remove).layer(DefaultBodyLimit::max(MAX_BODY_BYTES)))
        .route("/v1/artifacts/{id}/versions/{n}", get(version))
        .route("/v1/artifacts/{id}/file", get(file))
        .route("/v1/artifacts/{id}/as/{ext}", get(made_as))
        .route("/v1/artifacts/calc", post(calc).layer(DefaultBodyLimit::max(MAX_BODY_BYTES)))
        .route("/v1/artifacts/look", post(look))
        .merge(super::exports::router())
        .merge(super::redo::router())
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

/// The file itself.
async fn file(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    let Some((title, body)) = k.read(|s| s.artifact(&p.id, &id).map(|a| (a.title.clone(), a.body.clone()))) else { return err(StatusCode::NOT_FOUND, NONE) };
    let name = super::tool::file_name(&title, body.format().ext());
    let disposition = format!("attachment; filename=\"{name}\"");
    ([(header::CONTENT_TYPE, body.format().media_type().to_string()), (header::CONTENT_DISPOSITION, disposition)], body.bytes().to_vec()).into_response()
}

/// A document's design, as the person picks it in the app.
#[derive(Deserialize)]
struct LookOf {
    #[serde(default)]
    theme: ooxml::word::Theme,
    #[serde(default)]
    title: String,
}

/// A document's design worked out, for the app to draw it in: the same
/// `Look` the Word and PDF writers use.
async fn look(Caller(_): Caller, Json(b): Json<LookOf>) -> Response {
    match b.theme.problem() {
        Some(p) => err(StatusCode::BAD_REQUEST, p),
        None => Json(json!({ "look": b.theme.look(&b.title) })).into_response(),
    }
}

/// A spreadsheet being edited.
#[derive(Deserialize)]
struct Calc {
    sheet: ooxml::sheet::Workbook,
}

/// A spreadsheet the person is editing, worked out by the engine its file
/// is written with: what each cell shows now. Nothing is kept.
async fn calc(Caller(_): Caller, Json(b): Json<Calc>) -> Response {
    match tokio::task::spawn_blocking(move || ooxml::xlsx::computed(&b.sheet.resolved())).await {
        Ok(Ok(wb)) => Json(json!({ "sheet": wb })).into_response(),
        Ok(Err(e)) => err(StatusCode::BAD_REQUEST, e),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("the spreadsheet could not be worked out: {e}")),
    }
}

/// The artifact as another file Magnus makes from it: a presentation as a
/// PDF, a page per slide, or a picture of its slides; a document as a PDF.
async fn made_as(State(k): K, Caller(p): Caller, Path((id, ext)): Path<(String, String)>) -> Response {
    let Some((title, body)) = k.read(|s| s.artifact(&p.id, &id).map(|a| (a.title.clone(), a.body.clone()))) else { return err(StatusCode::NOT_FOUND, NONE) };
    match k.artifact_as(&p.id, &title, &body, &ext).await {
        Ok(Some((bytes, media_type))) => crate::library::attachment(&super::tool::file_name(&title, &ext), media_type, bytes),
        Ok(None) => err(StatusCode::UNSUPPORTED_MEDIA_TYPE, format!("a {} is not made into a .{ext} file", body.format().name())),
        Err(e) => err(StatusCode::BAD_GATEWAY, format!("Magnus could not draw it: {e:#}")),
    }
}

/// A version as the app draws it: a written file's parts (`{"word": …}`,
/// `{"sheet": …}`, `{"slides": …}` or `{"pdf": …}`), a text file's text, or
/// the file itself (an image, or a PDF the person added). A document comes
/// with its design worked out (`look`), which the app draws it in.
fn drawn(body: &Body, title: &str) -> serde_json::Value {
    let f = body.format();
    match body.parts() {
        Some(parts) => {
            let mut v = serde_json::to_value(&parts).unwrap_or_default();
            if let ooxml::Parts::Word(w) | ooxml::Parts::Pdf(w) = &parts {
                v["look"] = json!(w.theme.clone().unwrap_or_default().look(title));
            }
            v
        }
        None if f.is_text() => json!({ "text": body.markup() }),
        None => json!({ "file": base64::engine::general_purpose::STANDARD.encode(body.bytes()), "media_type": f.media_type() }),
    }
}

const NONE: &str = "no such artifact";

async fn list(State(k): K, Caller(p): Caller) -> Response {
    let mine: Vec<super::Artifact> = k.read(|s| s.artifacts_of(&p.id).into_iter().cloned().collect());
    let artifacts: Vec<serde_json::Value> = mine.iter().map(|a| listed(&k, &p.id, a)).collect();
    Json(json!({ "artifacts": artifacts })).into_response()
}

async fn one(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> Response {
    match k.read(|s| s.artifact(&p.id, &id).cloned()) {
        Some(a) => {
            let listed_v = listed(&k, &p.id, &a);
            let versions = json!(a.versions);
            let (body, title) = (a.body, a.title);
            let Ok(mut v) = tokio::task::spawn_blocking(move || drawn(&body, &title)).await else {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "the artifact could not be drawn");
            };
            v["artifact"] = listed_v;
            v["versions"] = versions;
            Json(v).into_response()
        }
        None => err(StatusCode::NOT_FOUND, NONE),
    }
}

/// One version, from its event, as the app draws it.
async fn version(State(k): K, Caller(p): Caller, Path((id, n)): Path<(String, u32)>) -> Response {
    let Some((seq, title)) = k.read(|s| s.artifact(&p.id, &id).and_then(|a| a.versions.iter().find(|m| m.number == n).map(|m| (m.seq, a.title.clone())))) else {
        return err(StatusCode::NOT_FOUND, "no such version");
    };
    match k.artifact_body_at(seq, &title).await {
        Ok(Some(body)) => {
            let Ok(mut v) = tokio::task::spawn_blocking(move || drawn(&body, &title)).await else {
                return err(StatusCode::INTERNAL_SERVER_ERROR, "the artifact could not be drawn");
            };
            v["version"] = json!(n);
            Json(v).into_response()
        }
        Ok(None) => err(StatusCode::GONE, "that version's text is gone"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Made {
    #[serde(default)]
    title: Option<String>,
    /// The file's name, its kind from its extension.
    name: String,
    /// The file, in base64.
    file: String,
}

/// A new version: an Office file's parts, a text file's text, or any
/// file in base64 (an earlier version restored).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    base: u32,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    word: Option<Word>,
    #[serde(default)]
    sheet: Option<ooxml::sheet::Workbook>,
    #[serde(default)]
    slides: Option<ooxml::slides::Deck>,
    /// A PDF Magnus wrote: its document's blocks.
    #[serde(default)]
    pdf: Option<Word>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    file: Option<String>,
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

/// An artifact made from a file the person adds.
async fn make(State(k): K, Caller(p): Caller, Json(b): Json<Made>) -> Response {
    let Some(format) = Format::of_path(&b.name) else { return err(StatusCode::BAD_REQUEST, format!("{:?} is not a kind of file an artifact is", b.name)) };
    let file = b.file;
    let Ok(decoded) = tokio::task::spawn_blocking(move || base64::engine::general_purpose::STANDARD.decode(file.as_bytes())).await else {
        return err(StatusCode::INTERNAL_SERVER_ERROR, "the artifact could not be read");
    };
    let Ok(bytes) = decoded else { return err(StatusCode::BAD_REQUEST, "file is not base64") };
    let stem = b.name.rsplit_once('.').map_or(b.name.as_str(), |(s, _)| s).to_string();
    let title = b.title.filter(|t| !t.trim().is_empty()).unwrap_or(stem);
    answered(k.artifact_make(Write { person: &p.id, run: None, title: Some(&title), body: Body::of_file(format, bytes) }, Kind::Doc).await)
}

async fn write(State(k): K, Caller(p): Caller, Path(id): Path<String>, Json(b): Json<Written>) -> Response {
    let Some((title, format)) = k.read(|s| s.artifact(&p.id, &id).map(|a| (a.title.clone(), a.format))) else { return err(StatusCode::NOT_FOUND, NONE) };
    let title_owned = b.title.clone().unwrap_or(title);
    let parts = [b.word.map(ooxml::Parts::Word), b.sheet.map(ooxml::Parts::Sheet), b.slides.map(ooxml::Parts::Slides), b.pdf.map(ooxml::Parts::Pdf)];
    let mut parts = parts.into_iter().flatten();
    let body = match (parts.next(), parts.next(), b.text, b.file) {
        (Some(p), None, None, None) => match tokio::task::spawn_blocking(move || Body::of_parts(&title_owned, &p)).await {
            Ok(body) => body,
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "the artifact could not be written"),
        },
        (None, None, Some(t), None) if format.is_text() => Body::of_file(format, t.into_bytes()),
        (None, None, None, Some(f)) => match tokio::task::spawn_blocking(move || base64::engine::general_purpose::STANDARD.decode(f.as_bytes())).await {
            Ok(Ok(bytes)) => Body::of_file(format, bytes),
            Ok(Err(_)) => return err(StatusCode::BAD_REQUEST, "file is not base64"),
            Err(_) => return err(StatusCode::INTERNAL_SERVER_ERROR, "the artifact could not be written"),
        },
        _ => return err(StatusCode::BAD_REQUEST, "send one of word, sheet, slides or pdf (a written file's parts), a text file's text, or its file"),
    };
    answered(k.artifact_edit(&id, b.base, Write { person: &p.id, run: None, title: b.title.as_deref(), body }).await)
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
