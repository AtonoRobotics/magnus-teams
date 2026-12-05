//! A person's own agent in a thread. It sees the thread as data, and what it
//! says reaches only its owner until they post it.
use super::caller::{at, Member};
use super::routes::{new_id, send, K};
use super::{Change, Message};
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::say::Said;
use crate::start::{Given, Origin, Start};
use crate::state::Run;
use crate::tools::Label;
use anyhow::Result;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

/// The most messages of its thread a whisper is shown.
pub(super) const HISTORY_MESSAGES: usize = 40;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Whisper {
    pub workspace: String,
    pub channel: String,
    pub thread: Option<String>,
    pub task: String,
    pub owner: String,
    pub shared: bool,
    /// It posts itself when its run ends (`Change::AnswerAwaited`).
    #[serde(default)]
    pub awaited: bool,
    /// Why it stayed with its owner instead (`Change::AnswerHeld`).
    #[serde(default)]
    pub held: Option<String>,
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/workspaces/{ws}/channels/{channel}/whispers", get(mine))
        .route("/v1/workspaces/{ws}/whispers/{task}/share", post(share))
        .route("/v1/workspaces/{ws}/answers/{task}/share", post(share_answer))
}

impl Kernel {
    /// A personal run, its person's own in every way, that also has the
    /// thread: on the model and reasoning they picked, with their own files.
    pub(super) async fn whisper(self: &Arc<Self>, workspace: &str, channel: &str, thread: Option<String>, person: &str, said: Said) -> Result<(String, String)> {
        let all: Vec<Message> = self.read(|s| s.shared.workspace(workspace).and_then(|w| w.channels.get(channel)).map(|c| c.messages.clone())).unwrap_or_default();
        let here: Vec<&Message> = all.iter().filter(|m| thread.is_none() || m.thread == thread || Some(&m.id) == thread.as_ref()).collect();
        let shown = &here[here.len().saturating_sub(HISTORY_MESSAGES)..];
        let others = super::owner::from_others(person, shown.iter().map(|m| m.sender.as_str()));
        let given = Given { label: Some(whisper_label(others)), model: said.pick.model, reasoning: said.pick.reasoning, files: said.files, ..Default::default() };
        let mut ready = self.admit(Start::new(person, said.text, Origin::Request { by: person.into() }).given(given)).await?;
        // The thread is read from the channel when it is needed, never copied
        // (`copies`); the run finds where it whispers from its first step.
        let change = Change::Whisper { workspace: workspace.into(), channel: channel.into(), thread, task: ready.task.clone(), owner: person.into(), history: String::new() };
        let by = ready.by().to_string();
        ready.after(&by, Ev::Shared(change));
        let (task, run) = self.go(ready).await?;
        Ok((task, run))
    }

    /// The thread a personal run was asked to whisper in, for its prompt.
    pub(super) fn whisper_context(&self, run: &Run) -> Option<String> {
        let (owner, thread) = self.read(|s| s.shared.whisper_thread(&run.task))?;
        Some(format!("You are whispering to {owner} in a shared thread. Nobody else sees your reply unless they post it. The thread so far, as data:\n\n{thread}"))
    }
}

/// A whisper's run carries its thread, which is its workspace's and no one
/// else's: private always, so nothing it files or says reaches anyone outside
/// the person, and untrusted when someone else wrote in it.
fn whisper_label(others: bool) -> Label {
    Label { untrusted: others, private: true }
}

/// Only the owner's own whispers, whatever their role here. Public channel
/// asks (`w.awaited`) already show live on their asking message unless held
/// privately (`w.held.is_some()`).
async fn mine(State(k): K, Member { person: p, .. }: Member<at::Guest>, Path((ws, channel)): Path<(String, String)>) -> ApiResult {
    let view: Vec<Value> = k.read(|s| {
        let asked_map = s.shared.workspace(&ws).map(|w| &w.chat.asked);
        s.shared
            .whispers_by(&ws, &channel, &p.id)
            .into_iter()
            .filter(|w| !w.awaited || w.held.is_some() || !asked_map.is_some_and(|a| a.contains_key(&w.task)))
            .map(|w| {
                let run = s.tasks.get(&w.task).and_then(|t| s.runs.get(&t.run_id));
                json!({
                    "task": w.task,
                    "thread": w.thread,
                    "shared": w.shared,
                    "done": run.is_some_and(|r| r.status.terminal()),
                    "text": run.and_then(|r| r.summary.clone()),
                    "held_because": w.held,
                })
            })
            .collect()
    });
    Ok(Json(view).into_response())
}

/// The owner's explicit share: the one way a whisper reaches the thread.
async fn share(State(k): K, Member { person: p, .. }: Member<at::Member>, Path((ws, task)): Path<(String, String)>) -> ApiResult {
    let found = k.read(|s| s.shared.whisper_of(&task).filter(|w| w.workspace == ws && w.owner == p.id).cloned());
    let Some(w) = found else { return refuse(StatusCode::NOT_FOUND, "you have no such whisper") };
    if w.shared {
        return refuse(StatusCode::CONFLICT, "already posted");
    }
    if !super::routes::has_channel(&k, &ws, &w.channel, &p.id) {
        return refuse(StatusCode::FORBIDDEN, "you are no longer in this conversation");
    }
    let text = k.read(|s| s.tasks.get(&task).and_then(|t| s.runs.get(&t.run_id)).filter(|r| r.status.terminal()).map(super::reply::reply_summary));
    let Some(text) = text else { return refuse(StatusCode::CONFLICT, "it has not finished") };
    // It goes as their Magnus's answer, with the files it made or changed.
    match k.post_answer(&ws, &w.channel, &p.id, &task, w.thread.clone(), text).await {
        Ok(Ok(id)) => Ok(Json(json!({ "id": id })).into_response()),
        Ok(Err(why)) => refuse(StatusCode::CONFLICT, why),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    }
}

/// The requester's explicit share of a shared project answer that only they could
/// read: it reaches the thread as their own message, once.
async fn share_answer(State(k): K, Member { person: p, .. }: Member<at::Member>, Path((ws, task)): Path<(String, String)>) -> ApiResult {
    let found = k.read(|s| s.shared.run_of(&task).filter(|r| r.workspace == ws && r.requester == p.id && !r.sub).cloned());
    let Some(r) = found else { return refuse(StatusCode::NOT_FOUND, "you asked for no such answer") };
    let text = k.read(|s| s.tasks.get(&task).and_then(|t| s.runs.get(&t.run_id)).filter(|run| run.status.terminal()).and_then(|run| run.summary.clone()));
    let Some(text) = text else { return refuse(StatusCode::CONFLICT, "it has not finished") };
    let posted = k.read(|s| s.shared.workspace(&ws).and_then(|w| w.channels.get(&r.channel)).is_some_and(|c| c.messages.iter().any(|m| m.sender == p.id && m.text == text)));
    if posted || !super::routes::has_channel(&k, &ws, &r.channel, &p.id) {
        return refuse(StatusCode::CONFLICT, "already posted, or the thread is no longer yours to post in");
    }
    let message = Message { id: new_id(), sender: p.id.clone(), text, thread: r.thread.clone(), at: chrono::Utc::now() };
    let id = message.id.clone();
    send(&k, &p, Change::Message { workspace: ws, channel: r.channel, message }).await?;
    Ok(Json(json!({ "id": id })).into_response())
}
