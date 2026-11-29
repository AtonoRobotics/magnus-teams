//! What a member does with a shared message, on the server: share it with
//! another member, save it to the workspace's files, and ask the agent again.
//! Each finds the message through what the member sees (`MemberView`), so
//! one they do not see is not there (404), and keeps the workspace's rules
//! itself rather than trusting the app to hide a button (403):
//! - an answer holding data only its requester may see is neither shared
//!   nor saved for the shared project (its requester posts it to the thread instead);
//! - a guest saves nothing and has the agent do nothing;
//! - only who asked asks again.
//!
//! Branch stays in the app: it opens a new private chat with the message
//! quoted in the composer, unsent, so the shared project's words reach the person's
//! own agent only when they send them (decisions/2026-11-13-team-message-actions-on-the-server.md).
use super::agent::volume_dir;
use super::caller::{at, Member};
use super::chat::Chat;
use super::chat_routes::{direct_between, name_of};
use super::member_view::ANSWER_PREFIX;
use super::routes::{new_id, post_and_ask, send, K};
use super::{Change, File, Message, Workspace};
use crate::api_error::{refuse, ApiError, ApiResult};
use crate::chat_entry::May;
use crate::conversation::{channel as conv, Conversation, NO_SUCH_MESSAGE};
use crate::kernel::Kernel;
use crate::message_file;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

/// How many numbered names a saved message tries before giving up.
const MAX_NAME_TRIES: usize = 100;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/workspaces/{ws}/channels/{channel}/messages/{id}/share", post(share))
        .route("/v1/workspaces/{ws}/channels/{channel}/messages/{id}/save", post(save))
        .route("/v1/workspaces/{ws}/channels/{channel}/messages/{id}/retry", post(retry))
}

/// A message as the member sees it, with what the routes here need.
struct Found {
    /// Who wrote it, by name.
    author: String,
    text: String,
    at: chrono::DateTime<chrono::Utc>,
    task: Option<String>,
    /// The channel's project, if it is in one.
    project: Option<String>,
    workspace: Workspace,
}

/// The message with words that this person sees and `allowed` lets them act
/// on: a 404 that does not say whether it exists, else a 403 saying `why`.
fn found(k: &Kernel, ws: &str, channel: &str, id: &str, person: &str, allowed: impl Fn(&May) -> bool, why: &str) -> ApiResult<Found> {
    let names = conv::names(k, ws);
    conv::read(k, ws, person, channel, &names, |c| {
        let e = c.act(id, allowed, why)?;
        if c.text(&e).is_empty() {
            return Err(ApiError::new(StatusCode::NOT_FOUND, NO_SUCH_MESSAGE));
        }
        let w = c.view.workspace();
        Ok(Found {
            author: c.speaker_name(&e),
            text: c.text(&e),
            at: c.said_at(&e).unwrap_or(c.now),
            task: e.task.clone(),
            project: w.channels.get(channel).and_then(|ch| ch.project.clone()),
            workspace: w.clone(),
        })
    })
}

/// What only its requester may see stays with them.
const PRIVATE: &str = "this answer holds data only its requester may see: they can post it to the thread themselves";

/// A message quoted, as a member passes it on.
fn quoted(who: &str, text: &str) -> String {
    let lines: Vec<String> = text.lines().map(|l| format!("> {l}")).collect();
    format!("{who} wrote:\n{}", lines.join("\n"))
}

/// The first of `name`, `name-2`, `name-3` … that is not on the volume, so a
/// saved message never writes over a file.
fn free_name(w: &Workspace, name: &str) -> Option<String> {
    let stem = name.strip_suffix(".md").unwrap_or(name);
    std::iter::once(name.to_string()).chain((2..=MAX_NAME_TRIES).map(|n| format!("{stem}-{n}.md"))).find(|n| !w.files.contains_key(n) && super::fit_name(n))
}

#[derive(Deserialize)]
struct ShareTo {
    person: String,
}

/// Send the message, quoted, to another member in a direct conversation.
/// One from a project's channel goes only to the project's people.
async fn share(State(k): K, Member { person: p, .. }: Member<at::Guest>, Path((ws, channel, id)): Path<(String, String, String)>, Json(b): Json<ShareTo>) -> ApiResult {
    let m = found(&k, &ws, &channel, &id, &p.id, |m| m.share, PRIVATE)?;
    let w = &m.workspace;
    if b.person == p.id || !w.members.contains_key(&b.person) {
        return refuse(StatusCode::NOT_FOUND, "no such member");
    }
    if !w.may_read(m.project.as_deref(), &b.person) {
        return refuse(StatusCode::FORBIDDEN, format!("{} is not in this channel's project", name_of(&k, &b.person)));
    }
    let mut people = vec![p.id.clone(), b.person.clone()];
    people.sort();
    let dm = direct_between(&k, &p, w, people).await?;
    let message = Message { id: new_id(), sender: p.id.clone(), text: quoted(&m.author, &m.text), thread: None, at: chrono::Utc::now() };
    let posted = message.id.clone();
    send(&k, &p, Change::Message { workspace: ws, channel: dm.clone(), message }).await?;
    Ok((StatusCode::CREATED, Json(json!({ "channel": dm, "id": posted }))).into_response())
}

/// Save the message as a Markdown file in the workspace's files, which the
/// whole shared project (or the channel's project) sees.
async fn save(State(k): K, Member { person: p, .. }: Member<at::Member>, Path((ws, channel, id)): Path<(String, String, String)>) -> ApiResult {
    let m = found(&k, &ws, &channel, &id, &p.id, |m| m.save, PRIVATE)?;
    let Some(name) = free_name(&m.workspace, &message_file::file_name(&m.text)) else { return refuse(StatusCode::CONFLICT, "too many files have that name") };
    let body = message_file::markdown(&m.author, &message_file::at_text(m.at), &m.text);
    let dir = volume_dir(&k, &ws);
    if let Err(e) = async {
        tokio::fs::create_dir_all(&dir).await?;
        tokio::fs::write(dir.join(&name), body.as_bytes()).await
    }
    .await
    {
        return refuse(StatusCode::INTERNAL_SERVER_ERROR, format!("{e}"));
    }
    let file = File { name: name.clone(), size: body.len() as u64, by: p.id.clone(), coedit: false };
    send(&k, &p, Change::File { workspace: ws.clone(), file }).await?;
    if m.project.is_some() {
        send(&k, &p, Change::Chat { workspace: ws, chat: Chat::FileIn { name: name.clone(), project: m.project } }).await?;
    }
    Ok((StatusCode::CREATED, Json(json!({ "name": name }))).into_response())
}

/// Ask the agent the same request again, where it was asked: who asked
/// posts their words again, and the agent takes them on.
async fn retry(State(k): K, Member { person: p, role, .. }: Member<at::Member>, Path((ws, channel, id)): Path<(String, String, String)>) -> ApiResult {
    let m = found(&k, &ws, &channel, &id, &p.id, |_| true, "")?;
    let Some(task) = m.task.as_deref().filter(|_| id.starts_with(ANSWER_PREFIX)) else { return refuse(StatusCode::BAD_REQUEST, "only the agent's answer is asked again") };
    super::may::check(&k, &ws, &channel, &id, &p.id, |m| m.retry, "only who asked asks again")?;
    let asked = m.workspace.chat.asked.get(task).and_then(|a| m.workspace.channels.get(&channel)?.messages.iter().find(|x| &x.id == a && !x.text.is_empty()).cloned());
    let Some(asked) = asked.filter(|a| !m.workspace.chat.unsent.contains(&a.id)) else { return refuse(StatusCode::CONFLICT, "the request is no longer here to ask again") };
    Ok(post_and_ask(&k, &p, role, &ws, &channel, asked.thread, asked.text, true, false, crate::say::Pick::default()).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_marks_every_line() {
        assert_eq!(quoted("Mo", "one\ntwo"), "Mo wrote:\n> one\n> two");
    }

    #[test]
    fn a_saved_message_never_writes_over_a_file() {
        let mut w = Workspace::default();
        assert_eq!(free_name(&w, "plan.md").as_deref(), Some("plan.md"));
        for n in ["plan.md", "plan-2.md"] {
            w.files.insert(n.into(), File { name: n.into(), size: 1, by: "someone".into(), coedit: false });
        }
        assert_eq!(free_name(&w, "plan.md").as_deref(), Some("plan-3.md"));
    }
}
