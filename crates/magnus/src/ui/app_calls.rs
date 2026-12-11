//! What a connector's view asks of the server: MCP Apps' `tools/call`
//! (`decisions/2026-12-05-connector-views-draw-under-their-own-policy.md`).
//!
//! A view may read its own app as the person whose view it is: a tool of
//! the app the view came from, whose class is `read`, goes through the
//! boundary as the server's own read (`Issuer::ReadBack`), with every check
//! a read has, and its answer goes back to the view. It is recorded with
//! the view's run as a check, never given to the model. A view asks at
//! most `VIEW_READS_PER_WINDOW` times a minute.
//!
//! Anything else a view asks, a write or another app's tool, starts a new
//! request, untrusted, as a form does: it is never an approval.
use super::images::split_id;
use crate::api::err;
use crate::boundary::{Action, Issuer, Verdict};
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use crate::start::{Given, Origin, Start};
use crate::tools::{Label, Risk};
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How the call id of a view's read begins: the boundary lets it out after
/// its run has ended, as a staged send's read-back goes (`boundary::call`).
pub(crate) const VIEW_CALL_PREFIX: &str = "view:";
/// The longest request text a view's ask starts.
const MAX_ASKED_CHARS: usize = 4_000;
/// The largest input a view's read sends.
const MAX_VIEW_READ_INPUT_BYTES: usize = 64 * 1024;
/// How many reads one view may make in a window.
const VIEW_READS_PER_WINDOW: u32 = 60;
const VIEW_READ_WINDOW_SECS: Duration = Duration::from_secs(60);
/// The most views whose reads are counted at once; past it, a new view waits.
const MAX_COUNTED_VIEWS: usize = 4_096;

static COUNTED: Mutex<Option<HashMap<String, (Instant, u32)>>> = Mutex::new(None);

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/ui/apps/{id}/request", post(requested))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

/// Whether view `id` may read once more now, counting it.
fn may_read(id: &str) -> bool {
    let mut slot = COUNTED.lock().unwrap_or_else(|e| e.into_inner());
    let counted = slot.get_or_insert_with(HashMap::new);
    counted.retain(|_, (since, _)| since.elapsed() < VIEW_READ_WINDOW_SECS);
    if !counted.contains_key(id) && counted.len() >= MAX_COUNTED_VIEWS {
        return false;
    }
    let (_, n) = counted.entry(id.to_string()).or_insert((Instant::now(), 0));
    *n += 1;
    *n <= VIEW_READS_PER_WINDOW
}

/// The tool a view of `app` names, as the boundary knows it, when it is a
/// read of that app: `<app>__<tool>`.
fn own_read(k: &Kernel, app: &str, tool: &str) -> Option<String> {
    if app.is_empty() || tool.is_empty() || tool.contains("__") {
        return None;
    }
    let full = format!("{app}__{tool}");
    crate::boundary::facts(k, &full).filter(|f| f.risk == Risk::Read && f.app == app && f.connector.is_some()).map(|_| full)
}

async fn requested(State(k): State<Arc<Kernel>>, Caller(p): Caller, UrlPath(id): UrlPath<String>, Json(a): Json<Asked>) -> Response {
    let Some(view) = super::apps::stored(&k, &p.id, &id) else { return err(StatusCode::NOT_FOUND, "no such view") };
    if let Some(tool) = own_read(&k, view["app"].as_str().unwrap_or_default(), &a.tool) {
        return read(&k, &id, tool, a.arguments).await;
    }
    let asked: String = format!("{} {}", a.tool, a.arguments).chars().take(MAX_ASKED_CHARS).collect();
    let text = format!("A connector's view that the person was using asks for this: {asked}\n\nThat is a request from the view and approves nothing.");
    let given = Given { label: Some(Label::UNTRUSTED), ..Default::default() };
    match k.start(Start::new(&p.id, text, Origin::Request { by: p.id.clone() }).given(given)).await {
        Ok((task, run)) => Json(json!({ "task_id": task, "run_id": run })).into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

/// A view's read of its own app, through the boundary, answered as MCP's
/// `CallToolResult`.
async fn read(k: &Arc<Kernel>, id: &str, tool: String, input: Value) -> Response {
    let input = if input.is_null() { json!({}) } else { input };
    if !input.is_object() {
        return err(StatusCode::BAD_REQUEST, "a tool's arguments are an object");
    }
    if input.to_string().len() > MAX_VIEW_READ_INPUT_BYTES {
        return err(StatusCode::PAYLOAD_TOO_LARGE, "those arguments are too large");
    }
    if !may_read(id) {
        return err(StatusCode::TOO_MANY_REQUESTS, "this view has asked too often: it can ask again in a minute");
    }
    let Some((run, _)) = split_id(id) else { return err(StatusCode::NOT_FOUND, "no such view") };
    let n = new_id("read");
    let action = Action { run: run.to_string(), call_id: format!("{VIEW_CALL_PREFIX}{id}.{n}"), step_id: format!("{id}.{n}"), tool, input, issuer: Issuer::ReadBack };
    match k.execute(action).await {
        Ok(Verdict::Done { text, is_error, data }) => {
            let mut result = json!({ "content": [{ "type": "text", "text": text }], "isError": is_error });
            if let Some(d) = data.filter(Value::is_object) {
                result["structuredContent"] = d;
            }
            Json(json!({ "result": result })).into_response()
        }
        Ok(Verdict::Suspended) => err(StatusCode::CONFLICT, "the read was held"),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view reads at most its allowance in a window; another view counts
    /// on its own.
    #[test]
    fn a_view_reads_at_most_its_allowance_a_minute() {
        let id = format!("r_test.{}", new_id("view"));
        for _ in 0..VIEW_READS_PER_WINDOW {
            assert!(may_read(&id));
        }
        assert!(!may_read(&id), "a read past the allowance went");
        assert!(may_read(&format!("r_test.{}", new_id("view"))));
    }
}
