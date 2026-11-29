//! Slack's sign-in, whose one registered redirect is an https address:
//! the browser comes to the server, which sends it on to the desktop app.

use super::sign_in::{send_on, Answer};
use super::SLACK_HANDOFF;
use crate::kernel::Kernel;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use std::collections::HashMap;
use std::sync::Arc;

/// Slack's browser comes here. A waiting sign-in is sent on to the desktop
/// app's loopback address with only its answer; anything else is an empty
/// 404. The code is not logged.
pub(crate) async fn slack_oauth_callback(State(k): State<Arc<Kernel>>, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(callback) = k.slack_callback() else { return StatusCode::NOT_FOUND.into_response() };
    let Some(state) = q.get("state").map(String::as_str).filter(|s| k.connecting.sign_ins.slack_open(s, &callback)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let field = |k: &str| q.get(k).map(String::as_str);
    send_on(&Answer { state, code: field("code"), iss: field("iss"), error: field("error"), error_description: None }.at(SLACK_HANDOFF))
}
