//! The report channel: one conversation in each Slack workspace, picked by
//! an admin from the channels Magnus is in, where a person's work posts a
//! report for everyone there (`decisions/2026-11-29-slack-report-channel.md`).
//!
//! Posting is the `slack_report` tool, called inside the work's own run, so
//! it passes the boundary as every send does: a run that read untrusted
//! content while holding private data (a routine over connector data) waits
//! for its person's approval before anything is posted (invariant 4), and
//! otherwise Auto Review judges it. The scrubber holds a credential at the
//! last step, since the boundary does not run it on a tool's text.
//!
//! - `GET /v1/slack/workspaces/{id}/channels`: the channels to pick from.
//! - `PUT /v1/slack/workspaces/{id}/report` `{"channel": "<id>" | null}`:
//!   set or clear it, an admin change (`admin_app::settings_gate`).

use super::api::{Room, SECTION_MAX_CHARS};
use super::install::admin_view;
use super::{install_of, settings, split, Slack, CHANNEL};
use crate::api_error::{refuse, ApiResult};
use crate::boundary::Action;
use crate::channels::{Change, ReportChannel};
use crate::compartment::query_gate::scrub_check;
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::Kernel;
use crate::people::rights;
use crate::tools::{obj, Audience, Builtin, Label, Risk};
use anyhow::{anyhow, Result};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Json, Router};
use chrono::Utc;
use magnus_adapter_proto::ToolSpec;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

/// The tool that posts a report to the person's report channel.
pub const TOOL: &str = "slack_report";
/// Its app: not "slack", which is the person-level connector's name.
pub const APP: &str = "report_channel";
/// What a routine's instructions say when its report goes to the channel
/// (the routine catalogue's checkbox, `desktop/ui/routine-catalogue.js`).
pub const ROUTINE_SENTENCE: &str = "When it is done, post the report to the company's Slack report channel with slack_report.";

/// A post others read, not taken back: an external action for the Rule of
/// Two, read by the company's people in that channel.
pub const BUILTINS: &[Builtin] = &[
    Builtin { name: TOOL, app: APP, risk: Risk::Irreversible, label: Label::PRINCIPAL, audience: Audience::Internal },
    Builtin { name: crate::shared::report::TOOL, app: APP, risk: Risk::Irreversible, label: Label::PRINCIPAL, audience: Audience::Internal },
];

type K = State<Arc<Kernel>>;

/// `GET /v1/slack/workspaces/{id}/channels`.
#[derive(Serialize, Debug, PartialEq)]
pub struct Rooms {
    pub channels: Vec<Room>,
}

/// `PUT /v1/slack/workspaces/{id}/report`: a channel Magnus is in, or none.
#[derive(Deserialize)]
pub struct Chosen {
    pub channel: Option<String>,
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/slack/workspaces/{id}/channels", get(rooms)).route("/v1/slack/workspaces/{id}/report", put(choose))
}

/// Where a workspace's report goes, once chosen.
pub fn report_channel(k: &Kernel, workspace: &str) -> Option<ReportChannel> {
    k.read(|s| s.channels.report_channel(CHANNEL, workspace).cloned())
}

/// The person's report channel: Magnus is reachable in Slack, the person
/// linked their Slack account, and their workspace has one. With the
/// workspace it is in.
pub fn report_of(k: &Kernel, person: &str) -> Option<(String, ReportChannel)> {
    if !super::available(k) {
        return None;
    }
    let b = k.read(|s| s.channels.binding_of(person, CHANNEL).cloned())?;
    let (workspace, _) = split(&b.account)?;
    report_channel(k, workspace).map(|r| (workspace.to_string(), r))
}

/// The channels the bot is in, said plainly when Slack refuses the list.
async fn member_channels(k: &Kernel, workspace: &str) -> std::result::Result<Vec<Room>, (StatusCode, String)> {
    let gone = || (StatusCode::NOT_FOUND, format!("Magnus is not in Slack workspace {workspace}"));
    let Some(s) = settings(k) else { return Err((StatusCode::CONFLICT, "Slack is not set up on this server: it needs [slack_bot]".into())) };
    if k.read(|st| st.channels.installs(CHANNEL).iter().all(|(w, _)| w != workspace)) {
        return Err(gone());
    }
    let install = install_of(k, workspace).ok_or_else(gone)?;
    let web = super::api::Web::new(&s.api_url).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))?;
    web.member_channels(&install.bot_token).await.map_err(|e| {
        let said = format!("{e:#}");
        if said.contains("missing_scope") {
            (StatusCode::CONFLICT, "Magnus's Slack app needs the channels:read and groups:read scopes: add them in the app's settings and reinstall it".into())
        } else {
            (StatusCode::BAD_GATEWAY, said)
        }
    })
}

async fn rooms(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin sees this");
    }
    match member_channels(&k, &id).await {
        Ok(channels) => Ok(Json(Rooms { channels }).into_response()),
        Err((code, why)) => refuse(code, why),
    }
}

async fn choose(State(k): K, Caller(p): Caller, Path(id): Path<String>, Json(b): Json<Chosen>) -> ApiResult {
    if !rights(&p).manages_shared_apps() {
        return refuse(StatusCode::FORBIDDEN, "only an admin picks the report channel");
    }
    let chosen = match b.channel.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        None => {
            if k.read(|s| s.channels.installs(CHANNEL).iter().all(|(w, _)| *w != id)) {
                return refuse(StatusCode::NOT_FOUND, format!("Magnus is not in Slack workspace {id}"));
            }
            None
        }
        Some(c) => match member_channels(&k, &id).await {
            Ok(rooms) => match rooms.into_iter().find(|r| r.id == c) {
                Some(r) => Some(r),
                None => return refuse(StatusCode::BAD_REQUEST, "Magnus is not in that channel: invite @Magnus to it in Slack first"),
            },
            Err((code, why)) => return refuse(code, why),
        },
    };
    let (chat, name) = chosen.map_or((None, None), |r| (Some(r.id), Some(r.name)));
    let c = Change::ReportChannel { channel: CHANNEL.into(), workspace: id, chat, name, by: p.id.clone(), at: Utc::now() };
    k.emit(&format!("person:{}", p.id), Ev::Channel(c)).await?;
    Ok(Json(admin_view(&k)).into_response())
}

/// The tool's spec, naming the channel it posts to.
pub fn spec(name: &str) -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: format!(
            "Post a report to the company's Slack report channel #{name}, where everyone in that channel reads it. Use it only when the person's instructions ask for the report to go there. Write only what is fit for all of them: never the person's private mail, files or remembered facts."
        ),
        input_schema: obj(json!({ "text": { "type": "string", "description": "The report, as it is posted." } }), &["text"]),
    }
}

/// Every spec the family can offer.
pub fn specs() -> Vec<ToolSpec> {
    vec![spec("report"), crate::shared::report::default_spec()]
}

impl Kernel {
    /// The report tools offered to `person`: Slack's report channel and any
    /// shared project channels they collaborate in.
    pub(crate) fn report_specs(&self, person: &str) -> Vec<ToolSpec> {
        let mut out: Vec<ToolSpec> = report_of(self, person).map(|(_, r)| spec(&r.name)).into_iter().collect();
        out.extend(self.shared_report_specs(person));
        out
    }

    /// Post the report, past the boundary: either to a shared project channel
    /// (`shared_report`) or to the workspace's Slack report channel (`slack_report`).
    pub(crate) async fn report_tool(&self, a: &Action) -> Result<(String, bool, Option<Value>)> {
        if a.tool == crate::shared::report::TOOL {
            return self.shared_report_tool(a).await;
        }
        let person = self.read(|s| s.runs.get(&a.run).map(|r| r.person.clone())).ok_or_else(|| anyhow!("unknown run {}", a.run))?;
        let (workspace, r) =
            report_of(self, &person).ok_or_else(|| anyhow!("there is no Slack report channel for this person: an admin picks one in Admin, and they link Slack in Settings"))?;
        let text = a.input["text"].as_str().unwrap_or_default().trim();
        if text.is_empty() {
            return Err(anyhow!("the report has no text"));
        }
        if let Some(why) = scrub_check(text) {
            return Err(anyhow!("nothing was posted to #{}: the scrubber flagged it ({why})", r.name));
        }
        let slack = Slack::now(self)?.ok_or_else(|| anyhow!("Slack is off on this server"))?;
        let token = slack.installs.get(&workspace).map(|i| i.bot_token.as_str()).ok_or_else(|| anyhow!("Magnus is not in Slack workspace {workspace}"))?;
        for piece in crate::channels::telegram::api::pieces(text, SECTION_MAX_CHARS) {
            slack.web.say(token, &r.id, None, &piece, None).await?;
        }
        Ok((format!("Posted the report to #{} in Slack.", r.name), false, Some(json!({ "channel": r.id, "name": r.name }))))
    }
}
