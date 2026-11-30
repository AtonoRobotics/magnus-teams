//! Starting a channel in a shared project by typing its name, and invitations.
use super::caller::{at, Member};
use super::routes::{new_id, K};
use super::Change;
use crate::api::err;
use crate::api_error::ApiResult;
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::{bail, Result};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

const MAX_NAME_CHARS: usize = 80;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/workspaces/{ws}/start", post(start)).merge(super::invites::router())
}

/// A channel name from whatever was typed: "Launch site" is `launch-site`.
pub fn channel_name(typed: &str) -> String {
    let words: Vec<String> = typed.trim().trim_start_matches('#').split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    words.join("-")
}

impl Kernel {
    /// Makes a channel in a shared project from its name alone.
    pub(super) async fn start_channel(&self, actor: &str, ws: &str, name: &str) -> Result<Value> {
        let name = name.trim();
        let slug = channel_name(name);
        if slug.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            bail!("it needs a short name");
        }
        let channel = new_id();
        self.emit(actor, Ev::Shared(Change::Channel { workspace: ws.into(), channel: channel.clone(), name: slug })).await?;
        Ok(json!({ "channel": channel }))
    }
}

#[derive(Deserialize)]
struct Start {
    name: String,
}

async fn start(State(k): K, Member { person: p, .. }: Member<at::Member>, Path(ws): Path<String>, Json(b): Json<Start>) -> ApiResult {
    Ok(match k.start_channel(&format!("person:{}", p.id), &ws, &b.name).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, format!("{e:#}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_is_named_from_what_was_typed() {
        assert_eq!(channel_name("Launch site"), "launch-site");
        assert_eq!(channel_name("#Alpha  testers!"), "alpha-testers");
        assert_eq!(channel_name("  ?? "), "");
    }
}
