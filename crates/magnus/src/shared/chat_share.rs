//! Sharing one of a person's own chats (decisions/2026-11-28-share-a-chat.md).
//!
//! A chat goes into the shared project its project became, for its members,
//! or on its own to the people its owner picks, in a shared space made for
//! it: they see that chat and nothing of the project it was in. Its words
//! move: they are posted there and the chat leaves its owner's own list.
//! Before it goes, the answers in it that used the owner's private data are
//! listed, and the owner shares them or leaves them out. The documents made
//! in it go with it, under the same rule: its members open and co-edit them
//! (decisions/2026-12-06-share-a-chat-from-chat.md). Someone a chat was
//! shared with does not open it to more people: adding someone asks its
//! owner, in their Approvals.

use super::routes::{membership, new_id, send, MAX_NAME_CHARS};
use super::{Change, Message, Role};
use crate::api::who;
use crate::api_error::{refuse, ApiResult};
use crate::chat_thread::{Entry, Kind};
use crate::config::Person;
use crate::events::Ev;
use crate::kernel::Kernel;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

type K = State<Arc<Kernel>>;

/// How much of an answer the private-answers list shows, in characters.
const EXCERPT_CHARS: usize = 120;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/chat/{thread}/share", get(preview).post(share))
}

/// One thing said in the chat, as it goes: who said it, what, when, and the
/// apps of the owner's whose private data an answer used.
struct Said {
    id: String,
    magnus: bool,
    text: String,
    at: chrono::DateTime<chrono::Utc>,
    private: Vec<String>,
}

/// What the chat says, in order: the person's messages and Magnus's answers.
async fn said(k: &Kernel, person: &str, thread: &str) -> anyhow::Result<Option<Vec<Said>>> {
    let Some(entries) = k.thread_entries(person, thread).await? else { return Ok(None) };
    let said = k.read(|s| {
        entries
            .iter()
            .filter(|e| matches!(e.kind, Kind::Message | Kind::Answer | Kind::Result))
            .filter_map(|e: &Entry| {
                let text = e.text();
                if text.trim().is_empty() {
                    return None;
                }
                let mut private: Vec<String> = e
                    .task_ids()
                    .iter()
                    .filter(|_| e.kind != Kind::Message)
                    .filter_map(|t| s.tasks.get(t))
                    .filter_map(|t| s.runs.get(&t.run_id))
                    .flat_map(|r| r.private_from.iter().cloned())
                    .collect();
                private.sort();
                private.dedup();
                Some(Said { id: e.id.clone(), magnus: e.kind != Kind::Message, text, at: e.at.unwrap_or_else(chrono::Utc::now), private })
            })
            .collect()
    });
    Ok(Some(said))
}

/// A document made in the chat: the owner's artifacts any of its turns
/// wrote, with the apps of the owner's whose private data went into it.
struct Doc {
    id: String,
    title: String,
    private: Vec<String>,
}

fn docs(k: &Kernel, person: &str, thread: &str) -> Vec<Doc> {
    k.read(|s| {
        let runs: std::collections::BTreeSet<String> = s
            .runs
            .values()
            .filter(|r| r.person == person && s.tasks.get(&r.task).and_then(|t| t.chat.as_ref()).is_some_and(|c| c.thread == thread))
            .map(|r| r.id.clone())
            .collect();
        s.artifacts
            .written_in(&runs)
            .filter(|a| a.person == person)
            .map(|a| {
                let mut private: Vec<String> = a.sources.iter().cloned().collect();
                if private.is_empty() && a.label.private {
                    private.push(String::new());
                }
                Doc { id: a.id.clone(), title: a.title.clone(), private }
            })
            .collect()
    })
}

/// An app's name as the person knows it; private data from no one app is
/// "private data".
fn app_name(k: &Kernel, app: &str) -> String {
    if app.is_empty() {
        return "private data".into();
    }
    k.connector(app).map_or_else(|| app.to_string(), |c| c.name)
}

/// The start of an answer as the person reads it: plain words on one line,
/// without the marks that make it bold, code or a heading in the chat.
pub(super) fn excerpt(text: &str) -> String {
    let one: String = unmarked(text).split_whitespace().collect::<Vec<_>>().join(" ");
    let mut cut: String = one.chars().take(EXCERPT_CHARS).collect();
    if one.chars().count() > EXCERPT_CHARS {
        cut.push('…');
    }
    cut
}

/// Markdown's marks taken out: emphasis, code ticks, heading and quote
/// marks, list bullets, and a link down to its words.
fn unmarked(text: &str) -> String {
    let lines = text.lines().map(|l| {
        let l = l.trim_start().trim_start_matches(['#', '>']).trim_start();
        l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")).unwrap_or(l)
    });
    let joined = lines.collect::<Vec<_>>().join("\n");
    let mut out = String::with_capacity(joined.len());
    let mut rest = joined.as_str();
    while let Some(c) = rest.chars().next() {
        // [words](address) keeps its words.
        if c == '[' {
            if let Some((words, after)) = rest[1..].split_once("](") {
                if let Some(end) = after.find(')') {
                    if !words.contains(']') {
                        out.push_str(words);
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
        }
        let doubled = rest.starts_with("**") || rest.starts_with("__") || rest.starts_with("~~");
        if doubled {
            rest = &rest[2..];
            continue;
        }
        if c == '`' {
            rest = &rest[1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The shared project the chat's project became, if it did.
fn project_of(k: &Kernel, thread: &str) -> Option<(String, String)> {
    k.read(|s| {
        let ws = crate::library::project_ref(s, thread)["shared_as"].as_str().map(String::from)?;
        s.shared.workspace(&ws).map(|w| (ws, w.name.clone()))
    })
}

/// Before sharing: where it can go, and the answers in it that used the
/// person's private data, each with the apps it came from.
async fn preview(State(k): K, h: HeaderMap, Path(thread): Path<String>) -> ApiResult {
    let p = who(&k, &h).await?;
    if let Some((ws, channel)) = k.read(|s| s.shared.shared_chat(&p.id, &thread)) {
        return Ok(Json(json!({ "shared_to": { "workspace": ws, "channel": channel } })).into_response());
    }
    let Some(said) = said(&k, &p.id, &thread).await? else { return refuse(StatusCode::NOT_FOUND, "no such chat") };
    let private: Vec<Value> = said
        .iter()
        .filter(|x| x.magnus && !x.private.is_empty())
        .map(|x| json!({ "id": x.id, "excerpt": excerpt(&x.text), "apps": x.private.iter().map(|a| app_name(&k, a)).collect::<Vec<_>>() }))
        .collect();
    let documents: Vec<Value> =
        docs(&k, &p.id, &thread).iter().map(|d| json!({ "id": d.id, "title": d.title, "apps": d.private.iter().map(|a| app_name(&k, a)).collect::<Vec<_>>() })).collect();
    let project = project_of(&k, &thread).map(|(id, name)| json!({ "id": id, "name": name }));
    Ok(Json(json!({ "private_answers": private, "documents": documents, "project": project })).into_response())
}

#[derive(Deserialize, Default)]
pub(crate) struct Share {
    /// The people it goes to, on its own.
    #[serde(default)]
    pub people: Vec<String>,
    /// Into the shared project its project became, for its members.
    #[serde(default)]
    pub into_project: bool,
    /// The answers that used the person's private data stay out.
    #[serde(default)]
    pub leave_out: bool,
}

async fn share(State(k): K, h: HeaderMap, Path(thread): Path<String>, Json(b): Json<Share>) -> ApiResult {
    let p = who(&k, &h).await?;
    share_as(&k, &p, thread, b).await
}

/// Share `p`'s chat `thread` as the review's Share does: from the app, or
/// when a chat turn the person asked to share ends (`share_chat`).
pub(crate) async fn share_as(k: &Kernel, p: &Person, thread: String, b: Share) -> ApiResult {
    if let Some((ws, channel)) = k.read(|s| s.shared.shared_chat(&p.id, &thread)) {
        return Ok((StatusCode::CONFLICT, Json(json!({ "error": "this chat is shared already", "workspace": ws, "channel": channel }))).into_response());
    }
    if k.read(|s| s.tasks.values().any(|t| t.person == p.id && t.chat.as_ref().is_some_and(|c| c.thread == thread) && !s.runs.get(&t.run_id).is_some_and(|r| r.status.terminal())))
    {
        return refuse(StatusCode::CONFLICT, "Magnus is still working in this chat: share it once it has answered");
    }
    let Some(said) = said(k, &p.id, &thread).await? else { return refuse(StatusCode::NOT_FOUND, "no such chat") };
    if said.is_empty() {
        return refuse(StatusCode::BAD_REQUEST, "this chat has nothing in it to share");
    }
    let title = excerpt(&said[0].text).chars().take(MAX_NAME_CHARS).collect::<String>();
    // Who it goes to: the shared project's members, or the people picked.
    let (ws, made) = if b.into_project {
        let Some((ws, _)) = project_of(k, &thread) else { return refuse(StatusCode::BAD_REQUEST, "this chat's project is not shared") };
        (ws, false)
    } else {
        if crate::people::rights(p).held_to_guest_limits() {
            return refuse(StatusCode::FORBIDDEN, "guests cannot share a chat");
        }
        let people: Vec<&String> = b.people.iter().filter(|x| **x != p.id).collect();
        if people.is_empty() {
            return refuse(StatusCode::BAD_REQUEST, "pick the people to share it with");
        }
        if let Some(missing) = people.iter().find(|x| k.person(x).is_none()) {
            return refuse(StatusCode::NOT_FOUND, format!("no such person: {missing}"));
        }
        (new_id(), true)
    };
    let readers: Vec<Person> = if made {
        b.people.iter().filter(|x| **x != p.id).filter_map(|x| k.person(x)).collect()
    } else {
        k.read(|s| s.shared.workspace(&ws).map(|w| w.members.keys().filter(|x| **x != p.id).cloned().collect::<Vec<_>>()))
            .unwrap_or_default()
            .iter()
            .filter_map(|x| k.person(x))
            .collect()
    };
    let going: Vec<&Said> = said.iter().filter(|x| !(b.leave_out && x.magnus && !x.private.is_empty())).collect();
    let documents = docs(k, &p.id, &thread);
    let (docs_going, docs_out): (Vec<&Doc>, Vec<&Doc>) = documents.iter().partition(|d| !(b.leave_out && !d.private.is_empty()));
    let doc_apps: Vec<String> = docs_going.iter().flat_map(|d| d.private.iter().cloned()).collect();
    if let Some(why) = barred(k, &readers, going.iter().flat_map(|x| x.private.iter()).chain(doc_apps.iter())) {
        return refuse(StatusCode::FORBIDDEN, why);
    }

    if made {
        send(k, p, Change::Created { workspace: ws.clone(), name: title.clone(), owner: p.id.clone() }).await?;
    }
    let channel = new_id();
    send(k, p, Change::Channel { workspace: ws.clone(), channel: channel.clone(), name: title }).await?;
    for x in &said {
        let left_out = b.leave_out && x.magnus && !x.private.is_empty();
        let text = if left_out {
            let apps: Vec<String> = x.private.iter().map(|a| app_name(k, a)).collect();
            format!("An answer that used {}'s {} was left out.", p.name, apps.join(", "))
        } else {
            x.text.clone()
        };
        let sender = if x.magnus { crate::agent_id::of(&p.id) } else { p.id.clone() };
        let message = Message { id: new_id(), sender, text, thread: None, at: x.at };
        send(k, p, Change::Message { workspace: ws.clone(), channel: channel.clone(), message }).await?;
    }
    // Its documents go with it: the members open and co-edit them there.
    let lines: Vec<String> = docs_going
        .iter()
        .map(|d| format!("- [{}](#/artifact/{})", d.title, d.id))
        .chain(docs_out.iter().map(|d| format!("- {} (left out: it used {}'s private data)", d.title, p.name)))
        .collect();
    if !lines.is_empty() {
        let message = Message { id: new_id(), sender: p.id.clone(), text: format!("Documents in this chat:\n{}", lines.join("\n")), thread: None, at: chrono::Utc::now() };
        send(k, p, Change::Message { workspace: ws.clone(), channel: channel.clone(), message }).await?;
    }
    if made {
        for person in &readers {
            membership(k, p, Role::Owner, &ws, &person.id, Some(Role::Member)).await?;
        }
    }
    let actor = format!("person:{}", p.id);
    let shared: Vec<(&str, Ev)> = docs_going
        .iter()
        .map(|d| (actor.as_str(), Ev::Artifact(crate::artifact::Change::Shared { id: d.id.clone(), workspace: ws.clone(), person: p.id.clone(), at: chrono::Utc::now() })))
        .collect();
    if !shared.is_empty() {
        k.emit_all(shared).await?;
    }
    send(k, p, Change::ChatShared { workspace: ws.clone(), channel: channel.clone(), person: p.id.clone(), thread, alone: made }).await?;
    Ok(Json(json!({ "workspace": ws, "channel": channel })).into_response())
}

/// Why the chat may not go to these readers: an answer or a document going
/// with it used an app one of them may not use.
fn barred<'a>(k: &Kernel, readers: &[Person], private: impl Iterator<Item = &'a String>) -> Option<String> {
    let apps: Vec<&String> = private.filter(|a| !a.is_empty()).collect();
    for to in readers {
        let mut no: Vec<String> = apps.iter().filter_map(|a| k.connector(a)).filter(|c| !crate::policy::may_use_app(to, c)).map(|c| c.name).collect();
        no.sort();
        no.dedup();
        if !no.is_empty() {
            return Some(format!("{} may not use {}, which answers or documents in this chat come from: leave those out, or share it without {}", to.name, no.join(", "), to.name));
        }
    }
    None
}

/// In a chat shared on its own, someone other than its owner adding a
/// person asks the owner instead, in their Approvals: the answer it gives
/// when it did.
pub(super) async fn ask_owner(k: &Kernel, p: &Person, ws: &str, person: &str) -> ApiResult<Option<axum::response::Response>> {
    let Some((owner, chat, member)) = k.read(|s| s.shared.workspace(ws).and_then(|w| w.chat_of.clone().map(|o| (o, w.name.clone(), w.members.contains_key(person))))) else {
        return Ok(None);
    };
    if owner == p.id || member {
        return Ok(None);
    }
    let Some(to) = k.person(person) else { return refuse(StatusCode::NOT_FOUND, "no such person") };
    let owner_name = k.person(&owner).map_or_else(|| owner.clone(), |o| o.name);
    let ev = Ev::Item {
        id: crate::kernel::new_id("item"),
        item_kind: RESHARE.into(),
        task: None,
        run: None,
        person: owner.clone(),
        summary: format!("{} asks to share your chat \"{chat}\" with {}", p.name, to.name),
        details: json!({ "workspace": ws, "chat": chat, "person": to.id, "person_name": to.name, "by": p.id, "by_name": p.name }),
    };
    k.emit(&format!("person:{}", p.id), ev).await?;
    Ok(Some((StatusCode::ACCEPTED, Json(json!({ "asked": owner_name }))).into_response()))
}

/// The inbox kind of a request to share someone's chat with one more person.
pub const RESHARE: &str = "reshare_request";

/// What approving a request to share a chat with one more person does: the
/// person joins it, while the chat is still its owner's and its asker in it.
pub(crate) fn approved(s: &crate::state::State, owner: &str, details: &Value) -> Result<Ev, &'static str> {
    let (ws, person, by) = (details["workspace"].as_str().unwrap_or_default(), details["person"].as_str().unwrap_or_default(), details["by"].as_str().unwrap_or_default());
    let Some(w) = s.shared.workspace(ws) else { return Err("the chat is no longer shared") };
    if w.chat_of.as_deref() != Some(owner) {
        return Err("the chat is no longer yours to share");
    }
    if !w.members.contains_key(by) {
        return Err("whoever asked has left the chat");
    }
    if w.members.contains_key(person) {
        return Err("they are in the chat already");
    }
    Ok(Ev::Shared(Change::Member { workspace: ws.into(), person: person.into(), role: Role::Member }))
}
