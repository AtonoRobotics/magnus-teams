//! Where Slack posts: the Events API (`EVENTS_PATH`) and interactivity
//! (`INTERACTIVITY_PATH`). Each request's signature and age are checked
//! first (`verify`); Slack's URL check is answered; anything else is
//! answered at once, inside Slack's three seconds, and handled after. In
//! Socket Mode Slack posts nothing here, and these paths answer 404.

use super::{inbound, settings, signing_secret, verify, EVENTS_PATH, INTERACTIVITY_PATH};
use crate::kernel::Kernel;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

type K = State<Arc<Kernel>>;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route(EVENTS_PATH, post(events)).route(INTERACTIVITY_PATH, post(interactivity))
}

/// How the request is refused, unless it is Slack's: while Slack is off
/// here or comes over Socket Mode, without a signing secret, or when its
/// signature or age does not check out.
fn refusal(k: &Kernel, headers: &HeaderMap, body: &[u8]) -> Option<StatusCode> {
    if settings(k).is_none_or(|s| s.socket_mode) {
        return Some(StatusCode::NOT_FOUND);
    }
    let Some(secret) = signing_secret(k) else { return Some(StatusCode::SERVICE_UNAVAILABLE) };
    let why = verify::refused(&secret, headers, body, chrono::Utc::now().timestamp())?;
    tracing::info!("slack: a request was refused: {why}");
    Some(StatusCode::UNAUTHORIZED)
}

async fn events(State(k): K, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(status) = refusal(&k, &headers, &body) {
        return status.into_response();
    }
    let Ok(v) = serde_json::from_slice::<Value>(&body) else { return StatusCode::BAD_REQUEST.into_response() };
    match v["type"].as_str() {
        Some("url_verification") => Json(json!({ "challenge": v["challenge"] })).into_response(),
        Some("event_callback") => {
            // Slack sends an event again when an answer is slow: it runs once.
            if v["event_id"].as_str().is_some_and(|id| k.slack.taken.first(id)) {
                tokio::spawn(inbound::event(k.clone(), v));
            }
            StatusCode::OK.into_response()
        }
        _ => StatusCode::OK.into_response(),
    }
}

async fn interactivity(State(k): K, headers: HeaderMap, body: Bytes) -> Response {
    if let Some(status) = refusal(&k, &headers, &body) {
        return status.into_response();
    }
    let payload = url::form_urlencoded::parse(&body).find(|(name, _)| name == "payload").map(|(_, v)| v.into_owned());
    let Some(v) = payload.and_then(|p| serde_json::from_str::<Value>(&p).ok()) else { return StatusCode::BAD_REQUEST.into_response() };
    tokio::spawn(inbound::interaction(k.clone(), v));
    StatusCode::OK.into_response()
}
