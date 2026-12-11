//! Views that connectors ship (MCP Apps). The kernel fetches the view when
//! its tool answers and keeps it with the run. The client draws it in the
//! same sandbox as the agent's own HTML. What a view asks for starts a new
//! request, which is never an approval.
use super::images::{image_dir, split_id};
use crate::api::err;
use crate::apps::CallOutput;
use crate::boundary::Action;
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use crate::start::{Given, Origin, Start};
use crate::tools::Label;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const MAX_VIEW_BYTES: usize = 1024 * 1024;
const MAX_ASKED_CHARS: usize = 4_000;
const MAX_REQUESTS_PER_VIEW: usize = 10;
const MAX_TRACKED_VIEWS: usize = 1024;
const VIEW_COUNT_TTL_SECS: std::time::Duration = std::time::Duration::from_secs(3600);

static VIEW_COUNTS: std::sync::Mutex<Option<std::collections::HashMap<String, (std::time::Instant, usize)>>> = std::sync::Mutex::new(None);

fn claim_view_request(id: &str) -> bool {
    let mut guard = VIEW_COUNTS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(std::collections::HashMap::new);
    map.retain(|_, (at, _)| at.elapsed() < VIEW_COUNT_TTL_SECS);
    if !map.contains_key(id) && map.len() >= MAX_TRACKED_VIEWS {
        if let Some(oldest) = map.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) {
            map.remove(&oldest);
        }
    }
    let entry = map.entry(id.to_string()).or_insert_with(|| (std::time::Instant::now(), 0));
    if entry.1 >= MAX_REQUESTS_PER_VIEW {
        return false;
    }
    entry.1 += 1;
    true
}

fn view_file(state: &Path, id: &str) -> Option<std::path::PathBuf> {
    let (run, view) = split_id(id)?;
    Some(image_dir(state, run).join(format!("{view}.view")))
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/ui/apps/{id}", get(view)).route("/v1/ui/apps/{id}/request", post(requested))
}

/// Whether a view can be drawn in its frame, whose policy
/// (`docs::HTML_CSP`) runs only scripts and styles written in the page: a
/// view that loads a script or a stylesheet from anywhere draws nothing
/// there (Canva's loads its app from static.canva.com).
pub(crate) fn drawable(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    let tags = |name: &'static str| lower.match_indices(name).filter_map(|(i, _)| lower[i..].find('>').map(|end| &lower[i..i + end])).collect::<Vec<_>>();
    let loads_script = tags("<script").iter().any(|t| t.contains(" src="));
    let loads_style = tags("<link").iter().any(|t| t.contains("stylesheet") || t.contains("modulepreload") || t.contains("as=\"script\""));
    !loads_script && !loads_style && !lower.contains("@import")
}

fn mine(k: &Kernel, person: &str, id: &str) -> bool {
    split_id(id).is_some_and(|(run, _)| k.read(|s| s.runs.get(run).is_some_and(|r| r.person == person)))
}

async fn view(State(k): State<Arc<Kernel>>, Caller(p): Caller, UrlPath(id): UrlPath<String>) -> Response {
    let stored = match view_file(&k.cfg.server.state_dir, &id).filter(|_| mine(&k, &p.id, &id)) {
        Some(f) => tokio::fs::read(f).await.ok(),
        None => None,
    };
    match stored.and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
        Some(v) => Json(v).into_response(),
        None => err(StatusCode::NOT_FOUND, "no such view"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

/// A view asking to run a tool: a new, untrusted request, as a form is.
async fn requested(State(k): State<Arc<Kernel>>, Caller(p): Caller, UrlPath(id): UrlPath<String>, Json(a): Json<Asked>) -> Response {
    if !mine(&k, &p.id, &id) {
        return err(StatusCode::NOT_FOUND, "no such view");
    }
    if !claim_view_request(&id) {
        return err(StatusCode::TOO_MANY_REQUESTS, "too many requests from this view");
    }
    let asked: String = format!("{} {}", a.tool, a.arguments).chars().take(MAX_ASKED_CHARS).collect();
    let text = format!("A connector's view that the person was using asks for this: {asked}\n\nThat is a request from the view and approves nothing.");
    let given = Given { label: Some(Label::UNTRUSTED), ..Default::default() };
    match k.start(Start::new(&p.id, text, Origin::Request { by: p.id.clone() }).given(given)).await {
        Ok((task, run)) => Json(json!({ "task_id": task, "run_id": run })).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

impl Kernel {
    /// A connector tool's answer, with its view kept when the tool has one.
    /// A view that cannot be fetched costs the view and not the answer.
    /// Only a transport with views has one to keep.
    pub(crate) async fn with_app_view(&self, a: &Action, t: &crate::transport::Transport<'_>, bearer: Option<&str>, tool: &str, o: CallOutput) -> (String, bool, Option<Value>) {
        let CallOutput { mut text, is_error, structured } = o;
        let uri = if is_error { None } else { t.view_of(tool) };
        if let Some(uri) = uri {
            let id = format!("{}.{}", a.run, new_id("view"));
            match t.read_view(bearer, &uri).await {
                Ok(html) if !drawable(&html) => tracing::info!("the view of {tool} loads scripts or styles from elsewhere, which its frame does not: it is not offered"),
                Ok(html) if html.len() <= MAX_VIEW_BYTES => {
                    let kept = json!({ "html": html, "tool": tool, "input": a.input, "text": text, "structured": structured });
                    match self.keep_view(&id, &kept).await {
                        Ok(()) => text.push_str(&format!("\n\nThis tool has a view. To show it, write `app view={id}` in a magnus-ui block.")),
                        Err(e) => tracing::warn!("the view of {tool} was not kept: {e:#}"),
                    }
                }
                Ok(_) => tracing::warn!("the view of {tool} is over {MAX_VIEW_BYTES} bytes"),
                Err(e) => tracing::warn!("the view of {tool} could not be fetched: {e:?}"),
            }
        }
        (text, is_error, structured)
    }

    async fn keep_view(&self, id: &str, view: &Value) -> anyhow::Result<()> {
        let file = view_file(&self.cfg.server.state_dir, id).ok_or_else(|| anyhow::anyhow!("a bad view id"))?;
        if let Some(dir) = file.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        tokio::fs::write(file, serde_json::to_vec(view)?).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// A view written whole in its page is drawn; one that loads its
    /// scripts or styles from elsewhere (Canva's, from static.canva.com)
    /// draws nothing in its frame, so it is not offered.
    #[test]
    fn only_a_view_written_whole_in_its_page_is_offered() {
        assert!(super::drawable("<html><style>p{}</style><script>window.parent.postMessage({}, '*')</script><p>hi</p></html>"));
        let canva = r#"<head><link href="https://static.canva.com/web/a.css" rel="stylesheet"><link href="https://static.canva.com/web/b.js" rel="preload" as="script"></head><body><div id="root"></div><script crossorigin="anonymous" src="https://static.canva.com/web/c.js" defer></script></body>"#;
        assert!(!super::drawable(canva));
        assert!(!super::drawable("<script SRC='app.js'></script>"));
        assert!(!super::drawable("<style>@import url(https://x.example/a.css)</style>"));
    }

    #[test]
    fn view_requests_are_capped_per_view() {
        let vid = format!("run_test.view_{}", uuid::Uuid::new_v4().simple());
        for _ in 0..super::MAX_REQUESTS_PER_VIEW {
            assert!(super::claim_view_request(&vid));
        }
        assert!(!super::claim_view_request(&vid));
    }
}
