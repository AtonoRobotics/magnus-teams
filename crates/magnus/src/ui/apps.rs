//! Views that connectors ship (MCP Apps). The kernel fetches the view when
//! its tool answers and keeps it with the run, with the policy its frame is
//! drawn under (`view_policy`): its scripts and styles, and the outside
//! addresses its connector's manifest allows of those it asks for. The
//! client draws it in a sandbox of its own origin. What a view asks of the
//! server is in `app_calls`.
use super::images::{image_dir, split_id};
use super::view_policy;
use crate::api::err;
use crate::apps::CallOutput;
use crate::boundary::Action;
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

const MAX_VIEW_BYTES: usize = 1024 * 1024;

fn view_file(state: &Path, id: &str) -> Option<std::path::PathBuf> {
    let (run, view) = split_id(id)?;
    Some(image_dir(state, run).join(format!("{view}.view")))
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/ui/apps/{id}", get(view)).route("/v1/ui/apps/{id}/frame", post(frame))
}

fn mine(k: &Kernel, person: &str, id: &str) -> bool {
    split_id(id).is_some_and(|(run, _)| k.read(|s| s.runs.get(run).is_some_and(|r| r.person == person)))
}

/// A view kept with one of `person`'s runs, as kept.
pub(super) fn stored(k: &Kernel, person: &str, id: &str) -> Option<Value> {
    let bytes = view_file(&k.cfg.server.state_dir, id).filter(|_| mine(k, person, id)).and_then(|f| std::fs::read(f).ok())?;
    serde_json::from_slice(&bytes).ok()
}

/// The policy a kept view's frame is drawn under: the one kept with it, or,
/// for a view kept before views had their own, the agent's HTML's.
fn policy_of(v: &Value) -> &str {
    v["csp"].as_str().unwrap_or(super::docs::HTML_CSP)
}

async fn view(State(k): State<Arc<Kernel>>, Caller(p): Caller, UrlPath(id): UrlPath<String>) -> Response {
    match stored(&k, &p.id, &id) {
        Some(mut v) => {
            let csp = policy_of(&v).to_string();
            v["csp"] = json!(csp);
            Json(v).into_response()
        }
        None => err(StatusCode::NOT_FOUND, "no such view"),
    }
}

/// The view's frame: its page, served once under the view's own policy and
/// a sandbox (`frames`). The policy is the server's, never the client's.
/// With a view site (`[server] view_origin`), the page is served on its
/// app's view host, with an origin of its own (`own_origin`); without one,
/// on this server with an opaque origin, and the desktop app may serve the
/// same page and policy itself.
async fn frame(State(k): State<Arc<Kernel>>, Caller(p): Caller, h: HeaderMap, UrlPath(id): UrlPath<String>) -> Response {
    let Some(v) = stored(&k, &p.id, &id) else { return err(StatusCode::NOT_FOUND, "no such view") };
    let html = format!("<!doctype html>{}", v["html"].as_str().unwrap_or_default());
    let app = v["app"].as_str().unwrap_or_default();
    let made = match &k.cfg.server.view_origin {
        Some(site) if !app.is_empty() => {
            let here = h.get(header::HOST).and_then(|v| v.to_str().ok());
            let on = super::frames::ViewHost { host: site.host_for(app), ancestors: super::view_host::ancestors(&k, here) };
            super::frames::page_on(policy_of(&v), html, on).map(|url| json!({ "url": url, "own_origin": true }))
        }
        _ => super::frames::page(policy_of(&v), html).map(|url| json!({ "url": url, "own_origin": false })),
    };
    match made {
        Some(answer) => Json(answer).into_response(),
        None => err(StatusCode::TOO_MANY_REQUESTS, "too many pages are waiting"),
    }
}

impl Kernel {
    /// A connector tool's answer, with its view kept when the tool has one.
    /// A view that cannot be fetched costs the view and not the answer.
    /// Only a transport with views has one to keep. The view may load from
    /// outside only what `c`'s catalog manifest lists in `[view]`.
    pub(crate) async fn with_app_view(
        &self,
        a: &Action,
        c: &crate::config::Connector,
        t: &crate::transport::Transport<'_>,
        bearer: Option<&str>,
        tool: &str,
        o: CallOutput,
    ) -> (String, bool, Option<Value>) {
        let CallOutput { mut text, is_error, structured } = o;
        // Only the model is offered a view: a read the server or a view makes keeps none.
        let uri = if is_error || a.issuer != crate::boundary::Issuer::Model { None } else { t.view_of(tool) };
        if let Some(uri) = uri {
            let id = format!("{}.{}", a.run, new_id("view"));
            // The app whose tools the view may ask for: the action's, `<app>__<tool>`.
            let app = a.tool.strip_suffix(&format!("__{tool}")).unwrap_or_default();
            let ceiling = crate::catalog::manifest(&c.name).filter(|_| c.catalog).and_then(|m| m.view.as_ref());
            match t.read_view(bearer, &uri).await {
                Ok(v) => {
                    let (allowed, dropped) = view_policy::allowed(ceiling, &v.meta);
                    if !dropped.is_empty() {
                        tracing::info!("the view of {tool} asks for {dropped:?}, which {}'s manifest does not list: its frame does not allow them", c.name);
                    }
                    if !view_policy::drawable(&v.html, &allowed.resource) {
                        tracing::info!("the view of {tool} loads scripts or styles from addresses its frame does not allow: it is not offered");
                    } else if v.html.len() > MAX_VIEW_BYTES {
                        tracing::warn!("the view of {tool} is over {MAX_VIEW_BYTES} bytes");
                    } else {
                        let kept =
                            json!({ "html": v.html, "app": app, "tool": tool, "input": a.input, "text": text, "structured": structured, "csp": view_policy::policy(&allowed) });
                        match self.keep_view(&id, &kept).await {
                            Ok(()) => text.push_str(&format!("\n\nThis tool has a view. To show it, write `app view={id}` in a magnus-ui block.")),
                            Err(e) => tracing::warn!("the view of {tool} was not kept: {e:#}"),
                        }
                    }
                }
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
    use serde_json::json;

    /// A view kept before views had their own policy is drawn under the
    /// agent's HTML's, which loads nothing from elsewhere.
    #[test]
    fn a_view_kept_without_a_policy_is_drawn_under_the_strict_one() {
        assert_eq!(super::policy_of(&json!({ "html": "<p>" })), super::super::docs::HTML_CSP);
        assert_eq!(super::policy_of(&json!({ "csp": "default-src 'none'; img-src data:" })), "default-src 'none'; img-src data:");
    }
}
