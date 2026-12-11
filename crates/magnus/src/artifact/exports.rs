//! Exporting what Magnus shows, wherever it is shown
//! (decisions/2026-12-06-everything-exports.md). The app sends what it
//! drew: an answer's or a block's source (Markdown with magnus-ui), a
//! magnus-html block, or a table's rows. The server makes the file, Word and
//! Excel with the one OOXML writer, PDF and PNG with the one renderer the
//! artifact PDF uses, in a throwaway offline browser. The file is kept a
//! short while for the app to download it, for that person alone.
use super::{ooxml, page, MAX_ARTIFACT_BYTES};
use crate::api::err;
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use anyhow::{Context, Result};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type K = State<Arc<Kernel>>;

/// How long a made file waits to be downloaded.
const EXPORT_KEPT_SECS: u64 = 600;
/// The most made files kept at once, across everyone.
const MAX_EXPORTS_KEPT: usize = 64;
/// The most cells a table export holds.
const MAX_TABLE_CELLS: usize = 200_000;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/exports", post(make)).route("/v1/exports/{id}", get(fetch))
}

struct Made {
    person: String,
    name: String,
    media_type: &'static str,
    bytes: Vec<u8>,
    at: Instant,
}

static MADE: Mutex<BTreeMap<String, Made>> = Mutex::new(BTreeMap::new());

fn keep(m: Made) -> String {
    let id = new_id("export");
    let mut all = MADE.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, x| x.at.elapsed() < Duration::from_secs(EXPORT_KEPT_SECS));
    while all.len() >= MAX_EXPORTS_KEPT {
        let Some(oldest) = all.iter().min_by_key(|(_, x)| x.at).map(|(k, _)| k.clone()) else { break };
        all.remove(&oldest);
    }
    all.insert(id.clone(), m);
    id
}

/// What to make, from what the app shows.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    format: String,
    #[serde(default)]
    title: String,
    /// Markdown with magnus-ui blocks: an answer, or one block of it.
    #[serde(default)]
    text: Option<String>,
    /// A magnus-html block.
    #[serde(default)]
    html: Option<String>,
    /// A table, its header first.
    #[serde(default)]
    rows: Option<Vec<Vec<String>>>,
}

/// A file's name from a title: its words, lowercased, joined by dashes.
pub(super) fn named(title: &str, ext: &str) -> String {
    super::tool::file_name(title, ext)
}

/// The page an exported magnus-html block is drawn as: the policy it is
/// drawn under in the app, so nothing loads from anywhere.
fn html_page(body: &str) -> String {
    format!("<!doctype html><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"{}\">{body}", crate::ui::docs::HTML_CSP)
}

impl Kernel {
    /// A page drawn in a throwaway offline browser of its own, made for this
    /// export and gone after it: printed as a PDF, or photographed as a PNG.
    pub(crate) async fn render_export(&self, person: &str, html: &str, pdf: bool) -> Result<Vec<u8>> {
        let key = new_id("export");
        let drawn = self.render_page(&key, person, html, pdf).await;
        self.release_run(&key).await;
        let drawn = drawn?;
        let b64 = drawn[if pdf { "pdf_b64" } else { "image_b64" }].as_str().context("the browser drew nothing")?.to_string();
        tokio::task::spawn_blocking(move || base64::engine::general_purpose::STANDARD.decode(b64).context("the browser's file")).await?
    }

    /// Markdown with magnus-ui blocks as a file: md, docx, pdf or png.
    pub(crate) async fn source_file(&self, person: &str, title: &str, text: &str, format: &str) -> Result<Option<(Vec<u8>, &'static str)>> {
        Ok(Some(match format {
            "md" => (text.as_bytes().to_vec(), "text/markdown; charset=utf-8"),
            "docx" => {
                let title_owned = title.to_string();
                let text_owned = text.to_string();
                let bytes = tokio::task::spawn_blocking(move || ooxml::docx(&title_owned, &ooxml::markup::word_of(&text_owned))).await?;
                (bytes, ooxml::DOCX_TYPE)
            }
            "pdf" => (self.render_export(person, &page::html(text), true).await?, "application/pdf"),
            "png" => (self.render_export(person, &page::html(text), false).await?, "image/png"),
            _ => return Ok(None),
        }))
    }
}

async fn make(State(k): K, Caller(p): Caller, Json(b): Json<Asked>) -> Response {
    let title = if b.title.trim().is_empty() { "Magnus".to_string() } else { b.title.trim().to_string() };
    let too_big = |n: usize| n > MAX_ARTIFACT_BYTES;
    let made: Result<Option<(Vec<u8>, &'static str)>> = match (b.text, b.html, b.rows) {
        (Some(t), None, None) if !too_big(t.len()) => k.source_file(&p.id, &title, &t, &b.format).await,
        (None, Some(h), None) if !too_big(h.len()) => match b.format.as_str() {
            "pdf" => k.render_export(&p.id, &html_page(&h), true).await.map(|f| Some((f, "application/pdf"))),
            "png" => k.render_export(&p.id, &html_page(&h), false).await.map(|f| Some((f, "image/png"))),
            "html" => Ok(Some((h.into_bytes(), "text/html; charset=utf-8"))),
            _ => Ok(None),
        },
        (None, None, Some(rows)) if rows.iter().map(Vec::len).sum::<usize>() <= MAX_TABLE_CELLS => match b.format.as_str() {
            "xlsx" => {
                let title_owned = title.clone();
                tokio::task::spawn_blocking(move || ooxml::xlsx(&title_owned, &rows)).await.map(|bytes| Some((bytes, ooxml::XLSX_TYPE))).map_err(anyhow::Error::from)
            }
            _ => Ok(None),
        },
        (None, None, None) => return err(StatusCode::BAD_REQUEST, "send text, html or rows"),
        _ => return err(StatusCode::BAD_REQUEST, "send one of text, html or rows, within its size"),
    };
    match made {
        Ok(Some((bytes, media_type))) => {
            let name = named(&title, &b.format);
            let id = keep(Made { person: p.id.clone(), name: name.clone(), media_type, bytes, at: Instant::now() });
            Json(json!({ "id": id, "name": name })).into_response()
        }
        Ok(None) => err(StatusCode::BAD_REQUEST, format!("that does not export as {:?}", b.format)),
        Err(e) => err(StatusCode::BAD_GATEWAY, format!("the file could not be made: {e:#}")),
    }
}

async fn fetch(Caller(p): Caller, Path(id): Path<String>) -> Response {
    let found = {
        let all = MADE.lock().unwrap_or_else(|e| e.into_inner());
        all.get(&id).filter(|m| m.person == p.id && m.at.elapsed() < Duration::from_secs(EXPORT_KEPT_SECS)).map(|m| (m.name.clone(), m.media_type, m.bytes.clone()))
    };
    match found {
        Some((name, media_type, bytes)) => {
            ([(header::CONTENT_TYPE, media_type.to_string()), (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\""))], bytes).into_response()
        }
        None => err(StatusCode::NOT_FOUND, "no such file, or it is gone: export it again"),
    }
}

#[cfg(test)]
#[path = "exports_tests.rs"]
mod tests;
