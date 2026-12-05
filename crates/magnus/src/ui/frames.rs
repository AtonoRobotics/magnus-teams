//! Pages that run scripts. A frame made from `srcdoc` takes the app's own
//! content security policy, which forbids them, so each page is served once
//! under its own and a sandbox, even if opened directly: the agent's HTML
//! with no network, a connector's view with what its manifest allows
//! (`view_policy`).
use super::docs::HTML_CSP;
use crate::api::{err, who};
use crate::kernel::{new_id, Kernel};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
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
const FRAME_LIFETIME_SECS: Duration = Duration::from_secs(60);

/// A page waiting to be served once: when it was made, its policy, its
/// page, and, for a view's, the view host it is served on and who may frame
/// it there. A page is served on its own host alone: a view's never on the
/// server's.
struct Held {
    at: Instant,
    policy: String,
    html: String,
    on: Option<ViewHost>,
}

/// A view host a page is held for (`view_origin`), and the pages that may
/// frame it there (`view_host::ancestors`).
pub(super) struct ViewHost {
    pub host: String,
    pub ancestors: String,
}

static WAITING: Mutex<Option<HashMap<String, Held>>> = Mutex::new(None);

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/ui/frames", post(make)).route("/v1/ui/frames/{id}", get(serve))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Frame {
    html: String,
}

fn hold(policy: &str, html: String, on: Option<ViewHost>) -> Option<String> {
    let mut slot = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    let waiting = slot.get_or_insert_with(HashMap::new);
    waiting.retain(|_, h| h.at.elapsed() < FRAME_LIFETIME_SECS);
    if waiting.len() >= MAX_WAITING_FRAMES {
        return None;
    }
    let id = new_id("frame");
    waiting.insert(id.clone(), Held { at: Instant::now(), policy: policy.to_string(), html, on });
    Some(id)
}

/// A page held to be served once under `policy`, on this server: its address.
pub(super) fn page(policy: &str, html: String) -> Option<String> {
    hold(policy, html, None).map(|id| format!("{PAGES}{id}"))
}

/// A view's page held to be served once under `policy` on its view host: its address.
pub(super) fn page_on(policy: &str, html: String, on: ViewHost) -> Option<String> {
    let host = on.host.clone();
    hold(policy, html, Some(on)).map(|id| format!("https://{host}{PAGES}{id}"))
}

/// Where held pages are served, followed by their id.
pub(super) const PAGES: &str = "/v1/ui/frames/";

/// The page `id`, if it is held for `host` (None: this server's own) and
/// still fresh: its policy, page and who may frame it. One asked for on
/// another host stays held for its own.
fn claim(id: &str, host: Option<&str>) -> Option<(String, String, Option<String>)> {
    let mut slot = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    let waiting = slot.as_mut()?;
    let fits = waiting.get(id).is_some_and(|h| h.at.elapsed() < FRAME_LIFETIME_SECS && h.on.as_ref().map(|v| v.host.as_str()) == host);
    if !fits {
        return None;
    }
    waiting.remove(id).map(|h| (h.policy, h.html, h.on.map(|v| v.ancestors)))
}

async fn make(State(k): State<Arc<Kernel>>, h: HeaderMap, Json(b): Json<Frame>) -> Response {
    if let Err(r) = who(&k, &h).await {
        return *r;
    }
    if b.html.len() > MAX_FRAME_BYTES {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "that page is too large");
    }
    match page(HTML_CSP, b.html) {
        Some(url) => Json(json!({ "url": url })).into_response(),
        None => err(StatusCode::TOO_MANY_REQUESTS, "too many pages are waiting"),
    }
}

/// Needs no sign-in, since the frame has no origin to send one from. The
/// id is long, works once and soon stops working.
async fn serve(Path(id): Path<String>) -> Response {
    let Some((policy, html, _)) = claim(&id, None) else { return err(StatusCode::NOT_FOUND, "no such page") };
    let policy = format!("{policy}; sandbox allow-scripts");
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()), (header::CONTENT_SECURITY_POLICY, policy), (header::CACHE_CONTROL, "no-store".to_string())], html)
        .into_response()
}

/// A view's page on its view host (`view_host`): with an origin of its own
/// there, so with its storage, under its policy, framed only by the Magnus
/// pages it was held for, and told nothing of where it was framed from.
pub(super) fn serve_on(host: &str, id: &str) -> Response {
    let Some((policy, html, ancestors)) = claim(id, Some(host)) else { return err(StatusCode::NOT_FOUND, "no such page") };
    let ancestors = ancestors.unwrap_or_else(|| "'none'".to_string());
    let policy = format!("{policy}; sandbox allow-scripts allow-same-origin; frame-ancestors {ancestors}");
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::CACHE_CONTROL, "no-store".to_string()),
        (header::REFERRER_POLICY, "no-referrer".to_string()),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
    ];
    (headers, html).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_served_once_under_its_own_policy() {
        let id = hold(HTML_CSP, "<p>".to_string(), None).unwrap();
        assert_eq!(claim(&id, None), Some((HTML_CSP.to_string(), "<p>".to_string(), None)));
        assert_eq!(claim(&id, None), None);
        assert_eq!(claim("frame_unknown", None), None);
        let url = page("default-src 'none'; script-src https://static.canva.com", "<div>".to_string()).unwrap();
        let id = url.strip_prefix(PAGES).unwrap();
        assert_eq!(claim(id, None).map(|(p, _, _)| p).as_deref(), Some("default-src 'none'; script-src https://static.canva.com"));
    }

    /// A view's page is served on its own view host alone: asked for on the
    /// server, or on another app's view host, it stays held for its own.
    #[test]
    fn a_views_page_is_served_on_its_own_host_alone() {
        let on = ViewHost { host: "abc.views.example".to_string(), ancestors: "https://magnus.pyrallon.ai".to_string() };
        let url = page_on("default-src 'none'", "<div>".to_string(), on).unwrap();
        let id = url.strip_prefix("https://abc.views.example/v1/ui/frames/").unwrap();
        assert_eq!(claim(id, None), None, "the server served a view's page");
        assert_eq!(claim(id, Some("def.views.example")), None, "another app's host served it");
        let r = serve_on("abc.views.example", id);
        assert_eq!(r.status(), StatusCode::OK);
        let policy = r.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(policy.ends_with("; sandbox allow-scripts allow-same-origin; frame-ancestors https://magnus.pyrallon.ai"), "{policy}");
        assert_eq!(serve_on("abc.views.example", id).status(), StatusCode::NOT_FOUND, "served twice");
    }
}
