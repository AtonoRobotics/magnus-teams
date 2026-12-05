//! Who reads what a run says (decisions/2026-12-04-one-audience-for-a-run.md).
//!
//! A run answers its person alone, the members of a shared project's
//! conversation, or everyone in a chat app's channel where it was mentioned.
//! Where it was asked is written in the run's own start write (`start.rs`):
//! the conversation's `Change::Whisper`, the channel's `Change::Asked`. A
//! sub-agent answers where the run it works for does.
//!
//! Every reader of the person's own memory (loading it, the memory pass,
//! `memory_write`, `memory_forget`, `memory_search`), the pictures an app
//! made, both release gates and Auto Review's readers ask this one value.
//! Where others read, the person's memory is neither read nor changed: what
//! they told Magnus alone is not for the room, and what the room said is
//! not theirs to keep.

use crate::kernel::Kernel;
use crate::state::State;

/// What a memory tool answers where other people read.
pub(crate) const MEMORY_NOT_HERE: &str = "Personal memory is not used here: this work answers where other people read it (a shared project's conversation or a channel thread), so the person's remembered facts are neither read nor changed in it.";

/// Who reads what a run says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Audience {
    /// Its person alone: their own chats, tasks, schedules and reviews.
    Person,
    /// A shared project's conversation (a room, a direct or shared chat):
    /// its members who see it.
    Room { workspace: String, channel: String },
    /// A thread of a chat app's channel (a Slack mention): everyone in that
    /// channel.
    Thread { app: String, workspace: String, chat: String, thread: String },
}

impl Audience {
    /// Whether only its person reads it.
    pub fn alone(&self) -> bool {
        *self == Audience::Person
    }

    /// Who reads an answer posted there besides `person`, as Auto Review is
    /// told: what they are, and who.
    pub fn readers(&self, s: &State, person: &str) -> (&'static str, Vec<String>) {
        match self {
            Audience::Person => ("person", vec![]),
            Audience::Room { workspace, channel } => {
                let members = s.shared.workspace(workspace).map(|w| w.members.keys().filter(|p| p.as_str() != person && w.sees(channel, p)).cloned().collect()).unwrap_or_default();
                ("room_members", members)
            }
            Audience::Thread { app, chat, .. } => ("channel_members", vec![format!("everyone in the {} channel {chat}", crate::channels::title(app))]),
        }
    }
}

impl State {
    /// Who reads what `run` says, from where it, or the run it works for,
    /// was asked.
    pub(crate) fn audience(&self, run: &str) -> Audience {
        let top = self.sub_agents.top(run).unwrap_or_else(|| run.to_string());
        let Some(task) = self.runs.get(&top).map(|r| r.task.as_str()) else { return Audience::Person };
        if let Some(w) = self.shared.whisper_of(task) {
            return Audience::Room { workspace: w.workspace.clone(), channel: w.channel.clone() };
        }
        if let Some(a) = self.channels.asked_in(task) {
            return Audience::Thread { app: a.channel.clone(), workspace: a.workspace.clone(), chat: a.chat.clone(), thread: a.thread.clone() };
        }
        Audience::Person
    }
}

impl Kernel {
    /// What a memory tool answers in `run` instead of reading or changing
    /// the person's memory, when others read what it says.
    pub(crate) fn memory_closed(&self, run: &str) -> Option<&'static str> {
        (!self.read(|s| s.audience(run)).alone()).then_some(MEMORY_NOT_HERE)
    }
}

#[cfg(test)]
#[path = "audience_tests.rs"]
pub(crate) mod tests;
