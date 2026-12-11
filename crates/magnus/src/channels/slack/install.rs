//! Adding Magnus to a Slack workspace, from Admin: Add to Slack opens
//! Slack's OAuth v2 page with the app's bot scopes; Slack sends the
//! browser back to `INSTALL_RETURN_PATH` on the server's public address,
//! which trades the code for the workspace's bot token (with the client
//! secret of the Slack registration), keeps it in the vault, and records
//! the install. Taking Magnus out of a workspace drops its token.
//!
//! In Socket Mode the server may have no public address for Slack to send
//! the browser back to, so the admin pastes the bot token Slack shows once
//! the app is installed from its own settings (`POST /v1/slack/workspaces`);
//! Slack says which workspace it is for (`auth.test`).
//!
//! Such a company makes its own Slack app from the manifest Admin copies
//! (`GET /v1/slack/manifest`, `manifest`): Socket Mode on, and the same
//! bot user, scopes, events and shortcut as Magnus's own app.
//!
//! `POST /v1/slack/install`, `POST /v1/slack/workspaces` and
//! `DELETE /v1/slack/workspaces/{id}` are admin changes
//! (`admin_app::settings_gate`): stepped up and audited.

use super::api::{Install, Web};
use super::{
    app_token, settings, signing_secret, BOT_EVENTS, BOT_SCOPES, CHANNEL, EVENTS_PATH, INSTALL_RETURN_PATH, INSTALL_SECRET_PREFIX, INTERACTIVITY_PATH, REGISTRATION,
    SHORTCUT_CALLBACK,
};
use crate::api_error::{refuse, ApiResult};
use crate::channels::{Change, ReportChannel};
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::Kernel;
use crate::people::rights;
use anyhow::Result;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long an install an admin started may come back.
pub const INSTALL_STATE_SECS: Duration = Duration::from_secs(10 * 60);
/// Random bytes in an install's state.
const STATE_BYTES: usize = 24;
/// Maximum pending Slack installs kept at once.
const MAX_PENDING_INSTALLS: usize = 256;

type K = State<Arc<Kernel>>;

/// Installs started in Admin, by their state: who started each, and when.
#[derive(Default)]
pub struct Started(Mutex<HashMap<String, (String, Instant)>>);

impl Started {
    fn make_in(m: &mut HashMap<String, (String, Instant)>, state: String, person: &str, now: Instant, max: usize) {
        m.retain(|_, (_, at)| now.saturating_duration_since(*at) < INSTALL_STATE_SECS);
        while m.len() >= max && max > 0 {
            let Some(oldest) = m.iter().min_by_key(|(_, (_, at))| *at).map(|(k, _)| k.clone()) else { break };
            m.remove(&oldest);
        }
        m.insert(state, (person.to_string(), now));
    }

    fn make(&self, person: &str) -> String {
        use base64::Engine;
        let bytes: [u8; STATE_BYTES] = rand::random();
        let state = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        Self::make_in(&mut m, state.clone(), person, Instant::now(), MAX_PENDING_INSTALLS);
        state
    }

    /// Who started the install `state` came back for, taking it.
    fn take(&self, state: &str) -> Option<String> {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.remove(state).filter(|(_, at)| at.elapsed() < INSTALL_STATE_SECS).map(|(p, _)| p)
    }
}

/// `GET /v1/slack`: Magnus's Slack app as Admin shows it.
#[derive(Serialize, Debug, PartialEq)]
pub struct SlackAdmin {
    /// `[slack_bot]` is on.
    pub enabled: bool,
    /// Slack's events come over a connection Magnus opens (`socket_mode`),
    /// not to a public address.
    pub socket: bool,
    /// The app-level token Socket Mode connects with is in the vault.
    pub app_token: bool,
    /// The server has a public address, where Slack posts.
    pub public: bool,
    /// The signing secret is in the vault.
    pub signing_secret: bool,
    /// The Slack registration's client secret is here, for installing.
    pub client_secret: bool,
    pub workspaces: Vec<Workspace>,
    /// The addresses to give Slack, when there is a public one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub urls: Option<Urls>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub by: String,
    pub at: DateTime<Utc>,
    /// Where reports are posted for everyone there, once an admin chose it.
    pub report: Option<ReportChannel>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Urls {
    pub events: String,
    pub interactivity: String,
    pub redirect: String,
}

/// `POST /v1/slack/workspaces`: a workspace's bot token, as Slack shows it.
#[derive(Deserialize)]
pub struct Pasted {
    pub bot_token: String,
}

/// `POST /v1/slack/install`: where the admin's browser goes to add Magnus.
#[derive(Serialize, Debug, PartialEq)]
pub struct InstallLink {
    pub url: String,
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/slack", get(status))
        .route("/v1/slack/install", post(start))
        .route("/v1/slack/workspaces", post(paste))
        .route("/v1/slack/manifest", get(manifest_for_admin))
        .route("/v1/slack/workspaces/{id}", delete(remove))
        .route(INSTALL_RETURN_PATH, get(returned))
}

fn redirect(k: &Kernel) -> Option<String> {
    k.cfg.server.public_url.as_ref().map(|u| u.join(INSTALL_RETURN_PATH))
}

/// What Admin shows of Magnus's Slack app.
pub fn admin_view(k: &Kernel) -> SlackAdmin {
    let workspaces = k
        .read(|s| s.channels.installs(CHANNEL))
        .into_iter()
        .map(|(id, i)| Workspace { report: super::report::report_channel(k, &id), id, name: i.name, by: i.by, at: i.at })
        .collect();
    let urls = k.cfg.server.public_url.as_ref().map(|u| Urls { events: u.join(EVENTS_PATH), interactivity: u.join(INTERACTIVITY_PATH), redirect: u.join(INSTALL_RETURN_PATH) });
    let client_secret = crate::registrations::client(&k.vault, REGISTRATION).is_ok_and(|(_, s)| s.is_some());
    let socket = settings(k).is_some_and(|s| s.socket_mode);
    SlackAdmin {
        enabled: settings(k).is_some(),
        socket,
        app_token: app_token(k).is_some(),
        public: urls.is_some(),
        signing_secret: signing_secret(k).is_some(),
        client_secret,
        workspaces,
        urls,
    }
}

async fn status(State(k): K, Caller(p): Caller) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin sees this");
    }
    Ok(Json(admin_view(&k)).into_response())
}

async fn start(State(k): K, Caller(p): Caller) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin adds Magnus to Slack");
    }
    let (Some(s), Some(back)) = (settings(&k), redirect(&k)) else {
        return refuse(StatusCode::CONFLICT, "Slack is not set up on this server: it needs [slack_bot] and a public address");
    };
    let Ok(client_id) = crate::registrations::client_id(&k.vault, REGISTRATION) else {
        return refuse(StatusCode::CONFLICT, "this server has no Slack client yet");
    };
    let state = k.slack.installs.make(&p.id);
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    q.append_pair("client_id", &client_id).append_pair("scope", BOT_SCOPES).append_pair("redirect_uri", &back).append_pair("state", &state);
    Ok(Json(InstallLink { url: format!("{}?{}", s.authorize_url, q.finish()) }).into_response())
}

/// The Slack app manifest a company pastes at api.slack.com/apps to make its
/// own Magnus app for Socket Mode.
pub fn manifest() -> serde_json::Value {
    serde_json::json!({
        "display_information": { "name": "Magnus", "description": "Your Magnus, in Slack: DM it, @mention it in a thread, or send it a message." },
        "features": {
            "app_home": { "home_tab_enabled": false, "messages_tab_enabled": true, "messages_tab_read_only_enabled": false },
            "bot_user": { "display_name": "Magnus", "always_online": true },
            "shortcuts": [{ "name": "Send to Magnus", "type": "message", "callback_id": SHORTCUT_CALLBACK, "description": "Hand this message and its thread to your Magnus" }],
        },
        "oauth_config": { "scopes": { "bot": BOT_SCOPES.split(',').collect::<Vec<_>>() } },
        "settings": {
            "event_subscriptions": { "bot_events": BOT_EVENTS },
            "interactivity": { "is_enabled": true },
            "org_deploy_enabled": false,
            "socket_mode_enabled": true,
            "token_rotation_enabled": false,
        },
    })
}

async fn manifest_for_admin(Caller(p): Caller) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin sees this");
    }
    Ok(Json(manifest()).into_response())
}

async fn paste(State(k): K, Caller(p): Caller, Json(b): Json<Pasted>) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin adds Magnus to Slack");
    }
    let Some(s) = settings(&k) else { return refuse(StatusCode::CONFLICT, "Slack is not set up on this server: it needs [slack_bot]") };
    let token = b.bot_token.trim();
    if !token.starts_with("xoxb-") {
        return refuse(StatusCode::BAD_REQUEST, "paste the Bot User OAuth Token: it starts with xoxb-");
    }
    let i = match Web::new(&s.api_url)?.installed_as(token).await {
        Ok(i) if !i.workspace.is_empty() => i,
        Ok(_) => return refuse(StatusCode::BAD_REQUEST, "Slack did not say which workspace that token is for"),
        Err(e) => return refuse(StatusCode::BAD_REQUEST, format!("{e:#}")),
    };
    keep(&k, &p.id, i).await?;
    Ok(Json(admin_view(&k)).into_response())
}

async fn remove(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin takes Magnus out of Slack");
    }
    uninstalled(&k, &id, &p.id).await?;
    Ok(Json(admin_view(&k)).into_response())
}

/// Magnus is out of `workspace`: its token goes, and so does the install.
pub async fn uninstalled(k: &Kernel, workspace: &str, by: &str) -> Result<()> {
    if k.read(|s| s.channels.installs(CHANNEL).iter().all(|(w, _)| w != workspace)) {
        return Ok(());
    }
    // An empty entry: the vault keeps no token that no longer works.
    k.vault.put(&format!("{INSTALL_SECRET_PREFIX}{workspace}"), "")?;
    let now = Utc::now();
    let actor = format!("channel:{CHANNEL}");
    let mut evs = vec![(actor.as_str(), Ev::Channel(Change::Uninstalled { channel: CHANNEL.into(), workspace: workspace.into(), by: by.into(), at: now }))];
    // Its people's accounts there go with it: Magnus can no longer reach them.
    let theirs = k.read(|s| s.channels.bindings(CHANNEL)).into_iter().filter(|b| super::split(&b.account).is_some_and(|(w, _)| w == workspace));
    for b in theirs {
        evs.push((actor.as_str(), Ev::Channel(Change::Unlinked { person: b.person, channel: CHANNEL.into(), account: b.account, by: "channel".into(), at: now })));
    }
    k.emit_all(evs).await?;
    Ok(())
}

/// A page for the admin's browser, which shows nothing it was sent.
fn page(status: StatusCode, said: &str) -> Response {
    let body = format!(
        "<!doctype html><meta charset=utf-8><meta name=viewport content=\"width=device-width\"><title>Magnus</title><body style=\"font:16px system-ui;margin:3em auto;max-width:32em;padding:0 1em\"><p>{}</p>",
        html_escape(said)
    );
    let mut r = (status, Html(body)).into_response();
    r.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    r.headers_mut().insert(header::REFERRER_POLICY, header::HeaderValue::from_static("no-referrer"));
    r.headers_mut().insert(header::X_FRAME_OPTIONS, header::HeaderValue::from_static("DENY"));
    r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, header::HeaderValue::from_static("frame-ancestors 'none'"));
    r
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Slack sends the admin's browser back here. The state must be one an
/// admin started minutes ago; the code is traded for the bot token at once
/// and written nowhere but the vault.
async fn returned(State(k): K, Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(by) = q.get("state").and_then(|s| k.slack.installs.take(s)) else {
        return page(StatusCode::NOT_FOUND, "This link has expired. Press Add to Slack in Magnus again.");
    };
    if q.contains_key("error") {
        return page(StatusCode::OK, "Magnus was not added to Slack. You can close this page.");
    }
    match finish(&k, &by, q.get("code").map(String::as_str).unwrap_or_default()).await {
        Ok(name) => page(StatusCode::OK, &format!("Magnus is in the {name} Slack workspace now. You can close this page.")),
        Err(e) => {
            tracing::warn!("slack: an install did not finish: {e:#}");
            page(StatusCode::BAD_GATEWAY, "Slack did not finish adding Magnus. Press Add to Slack in Magnus again.")
        }
    }
}

async fn finish(k: &Kernel, by: &str, code: &str) -> Result<String> {
    let (Some(s), Some(back)) = (settings(k), redirect(k)) else { anyhow::bail!("Slack is not set up here") };
    let (client_id, secret) = crate::registrations::client(&k.vault, REGISTRATION)?;
    let secret = secret.ok_or_else(|| anyhow::anyhow!("no Slack client secret here"))?;
    let i = Web::new(&s.api_url)?.install(&client_id, &secret, code, &back).await?;
    keep(k, by, i).await
}

/// Keep a workspace's install: its token in the vault, the install recorded.
async fn keep(k: &Kernel, by: &str, i: Install) -> Result<String> {
    k.vault.put(&format!("{INSTALL_SECRET_PREFIX}{}", i.workspace), &serde_json::to_string(&i)?)?;
    let c = Change::Installed { channel: CHANNEL.into(), workspace: i.workspace.clone(), name: i.name.clone(), by: by.into(), at: Utc::now() };
    k.emit(&format!("person:{by}"), Ev::Channel(c)).await?;
    Ok(i.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_page_sets_no_store_no_referrer_and_clickjacking_headers() {
        let r = page(StatusCode::OK, "ok");
        let h = r.headers();
        assert_eq!(h.get(header::CACHE_CONTROL).and_then(|v| v.to_str().ok()), Some("no-store"));
        assert_eq!(h.get(header::REFERRER_POLICY).and_then(|v| v.to_str().ok()), Some("no-referrer"));
        assert_eq!(h.get(header::X_FRAME_OPTIONS).and_then(|v| v.to_str().ok()), Some("DENY"));
        assert_eq!(h.get(header::CONTENT_SECURITY_POLICY).and_then(|v| v.to_str().ok()), Some("frame-ancestors 'none'"));
    }

    #[test]
    fn pending_installs_cap_evicts_oldest() {
        let mut m = HashMap::new();
        let t0 = Instant::now();
        Started::make_in(&mut m, "s1".into(), "alice", t0, 2);
        Started::make_in(&mut m, "s2".into(), "bob", t0 + Duration::from_secs(1), 2);
        Started::make_in(&mut m, "s3".into(), "carl", t0 + Duration::from_secs(2), 2);
        assert_eq!(m.len(), 2);
        assert!(!m.contains_key("s1"));
    }
}
