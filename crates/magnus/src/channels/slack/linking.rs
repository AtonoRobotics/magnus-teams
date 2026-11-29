//! Linking a Slack account from the app.
//!
//! - `POST /v1/channels/slack/link`: Link in Settings. The person's Slack
//!   account is found by the email Slack has confirmed and bound at once;
//!   otherwise they get the address of Magnus's DM in Slack, where writing
//!   brings them a one-time link.
//! - `POST /v1/channels/slack/claim` `{code}`: that one-time link, opened in
//!   the app (`#/link/slack?code=`), binds the Slack account it was made
//!   for to the person signed in.
//! - `DELETE /v1/channels/slack`: unlink.

use super::inbound::{link, LINKED_BY_EMAIL};
use super::{account, available, Slack, CHANNEL};
use crate::api_error::{refuse, ApiResult};
use crate::channels::{Account, Change, Holder};
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

type K = State<Arc<Kernel>>;

/// Said in the DM once a link was claimed in the app.
pub const LINKED: &str = "You're linked: this Slack account is your Magnus account. Write here as you would in the app.";

/// What Link or a claimed link did: linked now, or where to go in Slack.
#[derive(Serialize, Debug, PartialEq)]
pub struct SlackLink {
    pub linked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    code: String,
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/channels/slack/link", post(start)).route("/v1/channels/slack/claim", post(claim)).route("/v1/channels/slack", delete(unlink))
}

/// The Slack account as Settings names it.
pub fn shown(k: &Kernel, person: &str) -> Option<String> {
    k.read(|s| s.channels.binding_of(person, CHANNEL).cloned()).map(|b| b.name.unwrap_or_else(|| "your Slack account".into()))
}

async fn start(State(k): K, Caller(p): Caller) -> ApiResult {
    let Some(slack) = Slack::now(&k)?.filter(|_| available(&k)) else {
        return refuse(StatusCode::CONFLICT, "Magnus is not in Slack yet: ask your admin to add it");
    };
    let email = k.accounts.local_person(&p.id).and_then(|l| l.email).filter(|e| !e.trim().is_empty());
    for (workspace, install) in &slack.installs {
        let Some(email) = email.as_deref() else { break };
        let Some(user) = slack.web.lookup(&install.bot_token, email.trim()).await? else { continue };
        let them = slack.web.person(&install.bot_token, &user).await?;
        let chat = slack.web.direct(&install.bot_token, &user).await?;
        let name = Some(them.name).filter(|n| !n.is_empty());
        if link(&k, &p.id, Account { account: account(workspace, &user), chat: chat.clone(), name }).await?.is_some() {
            slack.web.say(&install.bot_token, &chat, None, LINKED_BY_EMAIL, None).await?;
            return Ok(Json(SlackLink { linked: true, account: shown(&k, &p.id), url: None }).into_response());
        }
    }
    // Magnus's DM in Slack, where writing brings a one-time link.
    let url = slack.installs.iter().next().map(|(w, i)| format!("https://slack.com/app_redirect?app={}&team={w}", i.app));
    Ok(Json(SlackLink { linked: false, account: None, url }).into_response())
}

async fn claim(State(k): K, Caller(p): Caller, Json(c): Json<Claim>) -> ApiResult {
    let Some(Holder::Account(a)) = k.channel_links.take(c.code.trim(), CHANNEL, Utc::now()) else {
        return refuse(StatusCode::GONE, "This link was used or has expired. Write to Magnus in Slack for a new one.");
    };
    let chat = a.chat.clone();
    let workspace = super::split(&a.account).map(|(w, _)| w.to_string()).unwrap_or_default();
    if link(&k, &p.id, a).await?.is_none() {
        return refuse(StatusCode::CONFLICT, "This Slack account is someone else's in Magnus. They can unlink it in their Settings.");
    }
    if let Some((slack, i)) = Slack::now(&k)?.and_then(|s| s.installs.get(&workspace).cloned().map(|i| (s, i))) {
        if let Err(e) = slack.web.say(&i.bot_token, &chat, None, LINKED, None).await {
            tracing::info!("slack: a linked account was not told: {e:#}");
        }
    }
    Ok(Json(SlackLink { linked: true, account: shown(&k, &p.id), url: None }).into_response())
}

async fn unlink(State(k): K, Caller(p): Caller) -> ApiResult {
    if let Some(b) = k.read(|s| s.channels.binding_of(&p.id, CHANNEL).cloned()) {
        let c = Change::Unlinked { person: p.id.clone(), channel: CHANNEL.into(), account: b.account, by: "app".into(), at: Utc::now() };
        k.emit(&format!("person:{}", p.id), Ev::Channel(c)).await?;
    }
    Ok(Json(SlackLink { linked: false, account: None, url: None }).into_response())
}
