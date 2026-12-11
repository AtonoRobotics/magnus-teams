//! Pages that run scripts. A frame made from `srcdoc` takes the app's own
//! content security policy, which forbids them, so each page is served once
//! under its own: no network and a sandbox even if opened directly.
use super::docs::HTML_CSP;
use crate::api::err;
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use axum::extract::Path;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_FRAME_BYTES: usize = 2 * 1024 * 1024;
const MAX_WAITING_FRAMES: usize = 256;
const MAX_WAITING_FRAMES_PER_PERSON: usize = 16;
const FRAME_LIFETIME_SECS: Duration = Duration::from_secs(60);

struct WaitingFrame {
    person: String,
    at: Instant,
    html: String,
}

static WAITING: Mutex<Option<HashMap<String, WaitingFrame>>> = Mutex::new(None);

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/ui/frames", post(make)).route("/v1/ui/frames/{id}", get(serve))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    html: String,
}

fn hold_in(map: &mut HashMap<String, WaitingFrame>, person: &str, html: String, now: Instant) -> String {
    map.retain(|_, f| now.saturating_duration_since(f.at) < FRAME_LIFETIME_SECS);
    while map.values().filter(|f| f.person == person).count() >= MAX_WAITING_FRAMES_PER_PERSON {
        let Some(oldest) = map.iter().filter(|(_, f)| f.person == person).min_by_key(|(_, f)| f.at).map(|(k, _)| k.clone()) else { break };
        map.remove(&oldest);
    }
    while map.len() >= MAX_WAITING_FRAMES {
        let Some(oldest) = map.iter().min_by_key(|(_, f)| f.at).map(|(k, _)| k.clone()) else { break };
        map.remove(&oldest);
    }
    let id = new_id("frame");
    map.insert(id.clone(), WaitingFrame { person: person.to_string(), at: now, html });
    id
}

fn hold(person: &str, html: String) -> String {
    let mut slot = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    let waiting = slot.get_or_insert_with(HashMap::new);
    hold_in(waiting, person, html, Instant::now())
}

fn claim(id: &str) -> Option<String> {
    let mut slot = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    slot.as_mut()?.remove(id).filter(|f| f.at.elapsed() < FRAME_LIFETIME_SECS).map(|f| f.html)
}

async fn make(Caller(p): Caller, Json(b): Json<Frame>) -> Response {
    if b.html.len() > MAX_FRAME_BYTES {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "that page is too large");
    }
    let id = hold(&p.id, b.html);
    Json(json!({ "url": format!("/v1/ui/frames/{id}") })).into_response()
}

/// Needs no sign-in, since the frame has no origin to send one from. The
/// id is long, works once and soon stops working.
async fn serve(Path(id): Path<String>) -> Response {
    let Some(html) = claim(&id) else { return err(StatusCode::NOT_FOUND, "no such page") };
    let policy = format!("{HTML_CSP}; sandbox allow-scripts; frame-ancestors 'self'; form-action 'none'; base-uri 'none'");
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
            (header::CONTENT_SECURITY_POLICY, policy),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
        ],
        html,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_page_is_served_once_with_strict_security_headers() {
        let id = hold("alice", "<p>hi</p>".to_string());
        let resp = serve(Path(id.clone())).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let h = resp.headers();
        let csp = h.get(header::CONTENT_SECURITY_POLICY).unwrap().to_str().unwrap();
        assert!(csp.contains("sandbox allow-scripts"));
        assert!(csp.contains("frame-ancestors 'self'"));
        assert!(csp.contains("form-action 'none'"));
        assert!(csp.contains("base-uri 'none'"));
        assert_eq!(h.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(), "nosniff");
        assert_eq!(h.get(header::REFERRER_POLICY).unwrap(), "no-referrer");
        assert_eq!(claim(&id), None);
        assert_eq!(claim("frame_unknown"), None);
    }

    #[test]
    fn per_person_cap_prevents_one_user_from_starving_others() {
        let mut map = HashMap::new();
        let t0 = Instant::now();
        let bob_id = hold_in(&mut map, "bob", "bob-0".to_string(), t0);
        for i in 0..300 {
            hold_in(&mut map, "alice", format!("alice-{i}"), t0 + Duration::from_millis(i as u64 + 1));
        }
        assert!(map.contains_key(&bob_id), "alice flood evicted bob's frame");
        let alice_frames: Vec<&WaitingFrame> = map.values().filter(|f| f.person == "alice").collect();
        assert_eq!(alice_frames.len(), MAX_WAITING_FRAMES_PER_PERSON);
        assert!(!alice_frames.iter().any(|f| f.html == "alice-0"));
        assert!(alice_frames.iter().any(|f| f.html == "alice-299"));
    }
}
