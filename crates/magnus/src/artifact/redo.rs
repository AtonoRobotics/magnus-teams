//! Magnus redoes one element of an artifact while the person edits it
//! (decisions/2026-12-07-redo-one-element.md): a document's block, a
//! presentation's slide or a spreadsheet's cell, sent in the file's own
//! structure with what the rest of the file says and what the person asked
//! for. One model call, charged to the person, gives the element back in
//! the same structure; the app puts it in place, unsaved, where the person
//! keeps or undoes it.
use super::ooxml::Parts;
use super::Format;
use crate::api::err;
use crate::extract::Caller;
use crate::kernel::Kernel;
use crate::spend::allowance::Owner;
use crate::spend::paid::{Call, Payer, Refused};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use magnus_adapter_proto::{Block, Message, Role};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// The redone element's output allowance.
const REDO_MAX_TOKENS: u32 = 4096;
/// How much of the rest of the file goes with it.
const AROUND_MAX_CHARS: usize = 20_000;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/artifacts/{id}/redo", post(redo))
}

/// What the app sends: the element in its kind's structure, the file's
/// other words, and the person's ask (empty for a fresh take).
#[derive(Deserialize)]
struct Redo {
    element: Value,
    #[serde(default)]
    around: String,
    #[serde(default)]
    ask: String,
}

/// Each kind's element, as the model reads and writes it.
fn shape(format: Format) -> Option<&'static str> {
    Some(match format {
        Format::Docx | Format::Pdf => "{\"blocks\": [...]}: one or more blocks, each {\"type\": \"heading\", \"level\": 1-6, \"runs\"}, {\"type\": \"para\", \"runs\"}, {\"type\": \"item\", \"ordered\", \"level\": 0-8, \"runs\"}, {\"type\": \"quote\", \"runs\"}, {\"type\": \"code\", \"lines\"}, {\"type\": \"table\", \"rows\": [[runs per cell]]} or {\"type\": \"rule\"}; a run is {\"text\", \"bold\", \"italic\", \"underline\", \"strike\", \"code\", \"link\"}",
        Format::Pptx => "{\"slides\": [slide]}: one slide in the presentation's structure: {\"layout\", \"title\", \"subtitle\", \"body\", \"right\", \"picture\", \"table\", \"chart\", \"stats\", \"shapes\", \"background\", \"notes\"}; a picture named media:N stays that picture",
        Format::Xlsx => "{\"cell\": \"...\"}: the cell's value, one starting with = an Excel formula; the request names its column and row",
        _ => return None,
    })
}

async fn redo(State(k): State<Arc<Kernel>>, Caller(p): Caller, Path(id): Path<String>, Json(b): Json<Redo>) -> Response {
    let Some((title, format)) = k.read(|s| s.artifact(&p.id, &id).map(|a| (a.title.clone(), a.format))) else { return err(StatusCode::NOT_FOUND, "There is no such artifact.") };
    let Some(shape) = shape(format) else { return err(StatusCode::BAD_REQUEST, format!("Magnus changes a {} whole", format.name())) };
    if let Err(why) = checked(format, &b.element) {
        return err(StatusCode::BAD_REQUEST, why);
    }
    let around: String = b.around.chars().take(AROUND_MAX_CHARS).collect();
    let ask = match b.ask.trim() {
        "" => "nothing more: a new take on it".to_string(),
        a => a.to_string(),
    };
    let system = format!(
        "You redo one element of a file the person is editing: a {} titled \"{title}\". You get the element in the file's own structure, what the rest of the file says, and what the person asked for. The element is {shape}. Answer with the redone element alone, as JSON in that structure, nothing before or after it.",
        format.name()
    );
    // Its pictures by name, not their bytes, put back in the answer.
    let had = super::pictures::kept(Some(&b.element));
    let text = format!("The rest of the file:\n{around}\n\nThe element:\n{}\n\nThe person asked for: {ask}", super::pictures::named(b.element.clone()));
    let (adapter, model) = k.default_model();
    let call = Call {
        payer: Payer::Owner(Owner::Person(p.id.clone())),
        purpose: "artifact_redo",
        adapter: &adapter,
        model: &model,
        system: &system,
        messages: vec![Message { role: Role::User, content: vec![Block::Text { text }], state: None }],
        tools: vec![],
        max_tokens: REDO_MAX_TOKENS,
        servers_model: false,
        timeout: None,
    };
    let out = match k.paid_call(call, |_| None).await {
        Ok(paid) => paid.out,
        Err(e @ (Refused::Model(_) | Refused::Allowance(_))) => return err(StatusCode::FORBIDDEN, e.to_string()),
        Err(e) => return err(StatusCode::BAD_GATEWAY, e.to_string()),
    };
    let reply: String = out.blocks.iter().filter_map(|b| if let Block::Text { text } = b { Some(text.as_str()) } else { None }).collect();
    match redone(format, &reply, &had) {
        Ok(element) => Json(json!({ "element": element })).into_response(),
        Err(why) => err(StatusCode::BAD_GATEWAY, format!("Magnus did not give the element back in its structure: {why}")),
    }
}

/// The element as sent, checked against its kind's structure.
fn checked(format: Format, element: &Value) -> Result<Value, String> {
    if format == Format::Xlsx {
        return match element["cell"].as_str() {
            Some(c) => Ok(json!({ "cell": c })),
            None => Err("a spreadsheet's element is {\"cell\": \"...\"}".into()),
        };
    }
    let parts = Parts::of_content(format, element)?;
    let inner = serde_json::to_value(&parts).ok().and_then(|v| v.as_object().and_then(|o| o.values().next().cloned())).unwrap_or_default();
    let n = inner["blocks"].as_array().or_else(|| inner["slides"].as_array()).map_or(0, Vec::len);
    if n == 0 || (format == Format::Pptx && n != 1) {
        return Err(if format == Format::Pptx { "a presentation's element is one slide".into() } else { "the element has no blocks".into() });
    }
    Ok(inner)
}

/// The model's answer as the element, in its kind's structure: the JSON in
/// it, a slide on its own taken as the one slide, a cell's bare value as
/// the cell.
fn redone(format: Format, reply: &str, had: &[String]) -> Result<Value, String> {
    let json = match (reply.find('{'), reply.rfind('}')) {
        (Some(a), Some(z)) if z > a => serde_json::from_str::<Value>(&reply[a..=z]).ok(),
        _ => None,
    };
    let element = match (format, json) {
        (Format::Xlsx, Some(v)) if v["cell"].is_string() => v,
        (Format::Xlsx, _) => json!({ "cell": reply.trim().trim_matches('`').trim() }),
        (Format::Pptx, Some(v)) if v.get("slides").is_none() => json!({ "slides": [v] }),
        (_, Some(v)) => v,
        (_, None) => return Err("no JSON in it".into()),
    };
    checked(format, &super::pictures::restored(element, had)?)
}

#[cfg(test)]
#[path = "redo_tests.rs"]
mod tests;
