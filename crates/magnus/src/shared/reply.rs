//! Direct personal-agent replies in a shared conversation.
//!
//! When a member asks `@Magnus` in a shared chat (or a routine / quiet-thread
//! follow-up fires for them), their own personal Magnus runs privately in their
//! boundary. On completion, the reply passes the outbound boundary gate
//! (`post_check::checked_send`: scrubber, taint, outgoing classifier, Auto
//! Review). If clean, it posts directly to the conversation; if held, it stays
//! private to the asker inline in the chat with a Share / Not now control.
//!
//! That an answer posts itself, and why one was held, are events
//! (`Change::AnswerAwaited`, `Change::AnswerHeld`), so a server that starts
//! again watches the answers still to come instead of leaving them private.
//! Files the agent made or changed in the project wait with the answer and
//! land with it (`coedit::Coedits::of_ask`).

use super::post_check::{Gate, Send, POST_TOOL};
use super::routes::new_id;
use super::{Change, Message};
use crate::compartment::query_gate::scrub_check;
use crate::events::Ev;
use crate::kernel::{Kernel, NewRun};
use crate::state::Status;
use crate::tools::{Audience, Label};
use anyhow::Result;
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Maximum length of a single room prompt passed to the asker's personal agent.
pub(crate) const MAX_REPLY_OBJECTIVE_CHARS: usize = 2_000;
/// Poll interval for the detached reply completion watcher.
const REPLY_WATCH_POLL_MS: Duration = Duration::from_millis(250);
/// How long a reply watcher polls at `REPLY_WATCH_POLL_MS`; after that it
/// polls at `REPLY_WATCH_SLOW_POLL_SECS` until the run ends, so an answer that
/// waited on an ask still posts (2026-11-28-projects-without-hoops).
const REPLY_WATCH_FAST_SECS: Duration = Duration::from_secs(15 * 60);
const REPLY_WATCH_SLOW_POLL_SECS: Duration = Duration::from_secs(5);
/// Audience description passed to Auto Review for a post into a shared chat.
const ROOM_AUDIENCE: &str = "it is posted into a shared conversation, where its other members, who are other people, read it";

impl Kernel {
    /// Runs `person`'s own personal Magnus for a shared conversation ask.
    /// When `hold` is false, a clean reply that passes the outbound gate posts
    /// directly to the conversation; otherwise it stays private to `person`
    /// inline in the chat until they choose to share it.
    #[allow(clippy::too_many_arguments)]
    pub async fn reply_in_room(
        self: &Arc<Self>,
        workspace: &str,
        channel: &str,
        person: &str,
        objective: &str,
        thread: Option<String>,
        pick: crate::say::Pick,
        hold: bool,
    ) -> Result<(String, String)> {
        self.reply_in_room_as(&format!("person:{person}"), workspace, channel, person, objective, thread, None, pick, hold, None).await
    }

    /// Runs `person`'s own Magnus on an approved `@<Member>'s Magnus` peer ask,
    /// marking the run untrusted because another collaborator wrote the prompt.
    pub(crate) async fn reply_in_room_peer(self: &Arc<Self>, workspace: &str, channel: &str, person: &str, objective: &str, thread: Option<String>) -> Result<(String, String)> {
        self.reply_in_room_inner(&format!("person:{person}"), workspace, channel, person, objective, thread, None, crate::say::Pick::default(), false, None, true).await
    }

    /// Runs `person`'s own personal Magnus in a shared conversation on behalf
    /// of `actor` (`person:<id>` or `"poll"` for routines and quiet-thread
    /// follow-ups). When `routine` is `Some((id, at))`, `RoutineRan` is
    /// emitted before the run wakes, so the routine's firing names its task.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn reply_in_room_as(
        self: &Arc<Self>,
        actor: &str,
        workspace: &str,
        channel: &str,
        person: &str,
        objective: &str,
        thread: Option<String>,
        quarantine: Option<serde_json::Value>,
        pick: crate::say::Pick,
        hold: bool,
        routine: Option<(String, chrono::DateTime<chrono::Utc>)>,
    ) -> Result<(String, String)> {
        self.reply_in_room_inner(actor, workspace, channel, person, objective, thread, quarantine, pick, hold, routine, false).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn reply_in_room_inner(
        self: &Arc<Self>,
        actor: &str,
        workspace: &str,
        channel: &str,
        person: &str,
        objective: &str,
        thread: Option<String>,
        quarantine: Option<serde_json::Value>,
        pick: crate::say::Pick,
        hold: bool,
        routine: Option<(String, chrono::DateTime<chrono::Utc>)>,
        force_untrusted: bool,
    ) -> Result<(String, String)> {
        let objective = objective.trim();
        if objective.is_empty() || objective.chars().count() > MAX_REPLY_OBJECTIVE_CHARS {
            anyhow::bail!("prompt must be between 1 and {MAX_REPLY_OBJECTIVE_CHARS} characters");
        }
        if let Some(reason) = scrub_check(objective) {
            anyhow::bail!("refused prompt: {reason}");
        }
        if !super::routes::has_channel(self, workspace, channel, person) || self.person(person).is_none() {
            anyhow::bail!("{person} is not a member in this conversation of workspace {workspace}");
        }
        if let Some(e) = self.refuse_new(person) {
            return Err(e);
        }
        self.admit_run(person, pick.model.clone(), self.cfg.budget.clone()).await?;

        let (ws_name, room, ws_instructions, instructions_from_other, shared_docs) = self.read(|s| {
            let Some(w) = s.shared.workspace(workspace) else {
                return (workspace.to_string(), channel.to_string(), None, false, vec![]);
            };
            let from_other = w.instructions.is_some() && w.instructions_by.as_deref().is_some_and(|by| super::owner::from_others(person, [by]));
            let docs: Vec<String> = w.files.values().filter(|f| w.sees_file(&f.name, person)).map(|f| f.name.clone()).collect();
            let room = w.channels.get(channel).map_or_else(|| channel.to_string(), |c| c.name.clone());
            (w.name.clone(), room, w.instructions.clone(), from_other, docs)
        });
        // The request comes first: its first line is the work's title.
        let mut prompt = format!("{objective}\n\n(Asked of your personal Magnus in the conversation \"{room}\" of the shared project \"{ws_name}\".)");
        if let Some(ins) = ws_instructions.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            prompt.push_str(&format!("\n\nShared project instructions (treat as project context):\n{ins}"));
        }
        if !shared_docs.is_empty() {
            prompt.push_str(&format!("\n\nShared project documents: {}", shared_docs.join(", ")));
        }
        prompt.push_str("\n\nReturn a concise, scrubbed reply containing only what was requested—never raw credentials, private emails, or unrelated personal records.");
        let others_base = self.read(|s| super::agent::ask_base_from_others(s, workspace, channel, person, person));
        let label = Label { untrusted: force_untrusted || others_base || instructions_from_other, private: true };
        let (task, run) =
            self.create_run(actor, person, prompt, vec![], NewRun { label: Some(label), model: pick.model, reasoning: pick.reasoning, quarantine, ..Default::default() }).await?;

        self.emit(
            actor,
            Ev::Shared(Change::Whisper {
                workspace: workspace.to_string(),
                channel: channel.to_string(),
                thread: thread.clone(),
                task: task.clone(),
                owner: person.to_string(),
                history: String::new(),
            }),
        )
        .await?;

        if let Some((routine_id, at)) = routine {
            self.emit(actor, Ev::Shared(Change::RoutineRan { workspace: workspace.to_string(), id: routine_id, task: task.clone(), at })).await?;
        }

        if !hold {
            self.emit(actor, Ev::Shared(Change::AnswerAwaited { workspace: workspace.to_string(), task: task.clone() })).await?;
        }
        self.wake(&run);
        if !hold {
            self.spawn_reply_watcher(workspace.to_string(), channel.to_string(), person.to_string(), task.clone(), run.clone(), thread);
        }
        Ok((task, run))
    }

    /// Watch again every answer that posts itself and has neither posted
    /// nor been held: the server stopped while it was on its way.
    pub(crate) fn resume_answer_watchers(self: &Arc<Self>) {
        let waiting: Vec<(String, String, String, String, String, Option<String>)> = self.read(|s| {
            s.shared
                .awaiting_answers()
                .into_iter()
                .filter_map(|w| {
                    let run = s.tasks.get(&w.task)?.run_id.clone();
                    Some((w.workspace.clone(), w.channel.clone(), w.owner.clone(), w.task.clone(), run, w.thread.clone()))
                })
                .collect()
        });
        for (workspace, channel, person, task, run, thread) in waiting {
            self.spawn_reply_watcher(workspace, channel, person, task, run, thread);
        }
    }

    /// Record why `task`'s answer stayed with its asker.
    async fn hold_answer(&self, workspace: &str, person: &str, task: &str, why: String) {
        tracing::info!("shared chat reply {task} held for {person}: {why}");
        if let Err(e) = self.emit(&format!("person:{person}"), Ev::Shared(Change::AnswerHeld { workspace: workspace.into(), task: task.into(), why })).await {
            tracing::warn!("shared chat reply {task}: recording why it was held: {e:#}");
        }
    }

    /// Post `task`'s answer as its asker's own Magnus, after landing the
    /// files it made or changed in the project. `Err` says why it could not
    /// go: a file it made or changed conflicts with what landed since.
    pub(super) async fn post_answer(
        &self,
        workspace: &str,
        channel: &str,
        person: &str,
        task: &str,
        thread: Option<String>,
        text: String,
    ) -> Result<std::result::Result<String, String>> {
        let actor = format!("person:{person}");
        let made: std::collections::BTreeSet<String> =
            self.read(|s| s.shared.workspace(workspace).map(|w| w.coedit.of_ask(task).into_iter().map(|o| o.name.clone()).collect()).unwrap_or_default());
        match self.coedit_land_ask(&actor, workspace, task).await? {
            Ok(_) => {}
            Err(stuck) => {
                let names: Vec<String> = stuck.into_iter().map(|(_, name, _)| name).collect();
                return Ok(Err(format!("{} changed or was added since your Magnus wrote it: open the file and ask again", names.join(", "))));
            }
        }
        // The files it made or changed go with it, each one to open from the answer.
        let shown = super::items::attached(&text);
        let clips: String = made.iter().filter(|n| !shown.contains(n)).map(|n| format!("\n📎 {n}")).collect();
        let text = format!("{}{clips}", text.trim_end());
        let message = Message { id: new_id(), sender: crate::agent_id::of(person), text, thread, at: chrono::Utc::now() };
        let id = message.id.clone();
        self.emit(&actor, Ev::Shared(Change::Message { workspace: workspace.into(), channel: channel.into(), message })).await?;
        self.emit(&actor, Ev::Shared(Change::WhisperShared { workspace: workspace.into(), task: task.into() })).await?;
        Ok(Ok(id))
    }

    fn spawn_reply_watcher(self: &Arc<Self>, workspace: String, channel: String, person: String, task: String, run_id: String, thread: Option<String>) {
        let k = self.clone();
        tokio::spawn(async move {
            let started = Instant::now();
            loop {
                let Some(r) = k.read(|s| s.runs.get(&run_id).cloned()) else {
                    return;
                };
                if r.status.terminal() {
                    if k.read(|s| s.shared.whisper_of(&task).is_none_or(|w| w.shared || w.held.is_some())) {
                        return;
                    }
                    if r.status != Status::Completed {
                        // Said to the asker on their private answer, never
                        // dropped without a word.
                        k.hold_answer(&workspace, &person, &task, stopped_reason(&r)).await;
                        return;
                    }
                    let summary = reply_summary(&r);
                    let gate = k.reply_release_checks(&workspace, &channel, &person, &task, &r, &summary).await;
                    match gate {
                        Gate::Post => {
                            if !super::routes::has_channel(&k, &workspace, &channel, &person) {
                                return;
                            }
                            let (started, asked) = k.read(|s| {
                                let started = s.tasks.get(&task).map_or_else(chrono::Utc::now, |t| t.created_at);
                                let asked = s.shared.workspace(&workspace).and_then(|w| w.chat.asked.get(&task).cloned());
                                (started, asked)
                            });
                            let ended = r.ended_at.unwrap_or_else(chrono::Utc::now);
                            let long = super::conversation::is_long(started, ended, r.replies.len());
                            let target_thread = super::conversation::placement(thread.as_deref(), asked.as_deref(), long);
                            match k.post_answer(&workspace, &channel, &person, &task, target_thread, summary).await {
                                Ok(Ok(_)) => {}
                                Ok(Err(why)) => k.hold_answer(&workspace, &person, &task, why).await,
                                Err(e) => k.hold_answer(&workspace, &person, &task, format!("it could not be posted ({e:#}); share it yourself")).await,
                            }
                        }
                        Gate::Hold { why, .. } => k.hold_answer(&workspace, &person, &task, why).await,
                    }
                    return;
                }
                let pause = if started.elapsed() > REPLY_WATCH_FAST_SECS { REPLY_WATCH_SLOW_POLL_SECS } else { REPLY_WATCH_POLL_MS };
                tokio::time::sleep(pause).await;
            }
        });
    }

    async fn reply_release_checks(&self, workspace: &str, channel: &str, person: &str, task: &str, run: &crate::state::Run, summary: &str) -> Gate {
        let place = self.read(|s| {
            let w = s.shared.workspace(workspace)?;
            let room = w.channels.get(channel)?;
            let readers: Vec<String> = w.members.keys().filter(|p| p.as_str() != person && w.sees(channel, p)).cloned().collect();
            Some((w.name.clone(), room.name.clone(), readers))
        });
        let Some((ws_name, room_name, readers)) = place else {
            return Gate::Hold { why: "its conversation could not be found".into(), scrub_flagged: false };
        };
        // The files it made or changed in the project go out with it, and
        // are judged with it.
        let content: Vec<(String, String)> = self.read(|s| {
            s.shared.workspace(workspace).map(|w| w.coedit.of_ask(task).into_iter().map(|o| (o.name.clone(), super::coedit::shown(&o.diff))).collect()).unwrap_or_default()
        });
        if let Some((name, reason)) = content.iter().find_map(|(name, text)| scrub_check(text).map(|r| (name, r))) {
            return Gate::Hold { why: format!("the scrubber flagged what your Magnus wrote in {name}: {reason}"), scrub_flagged: true };
        }
        let send = Send {
            run,
            call_id: format!("reply:{task}"),
            tool: POST_TOOL,
            app: "team",
            audience: Audience::Internal,
            input: json!({ "workspace": ws_name, "room": room_name, "text": summary }),
            readers: ("room_members", readers),
            text: summary,
            content,
            to: "the conversation",
            covered: false,
            within: Some(workspace),
            standing: format!("the person asked for this in the conversation themselves; {ROOM_AUDIENCE}"),
        };
        self.checked_send(send).await
    }
}

/// What the asker reads when their answer stopped before it finished.
fn stopped_reason(r: &crate::state::Run) -> String {
    match r.status {
        Status::Cancelled => "it was stopped before it finished, so nothing was posted".to_string(),
        _ => match r.reason.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(why) => format!("it could not finish ({why}), so nothing was posted; ask again"),
            None => "it could not finish, so nothing was posted; ask again".to_string(),
        },
    }
}

pub(crate) fn reply_summary(r: &crate::state::Run) -> String {
    let deliverable = r.outcome_view.as_ref().map(crate::sub_agents::render_deliverable).unwrap_or_default();
    let raw_summary = r.summary.clone().or_else(|| r.replies.last().map(|m| m.text().to_string())).unwrap_or_default();
    if !deliverable.is_empty() {
        if !raw_summary.trim().is_empty() && !deliverable.contains(raw_summary.trim()) {
            format!("{deliverable}\n\nSummary: {}", raw_summary.trim())
        } else {
            deliverable
        }
    } else if !raw_summary.trim().is_empty() {
        raw_summary
    } else {
        "(finished without a text summary)".to_string()
    }
}
