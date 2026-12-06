//! What goes out on a channel, for every channel the same: a message is
//! sent piece by piece and each piece sent is recorded, so a retry goes on
//! from the first piece not sent and never posts one twice. A failure is
//! recorded and tried again after `SEND_RETRY_AFTER_SECS`; after
//! `SEND_TRIES_MAX` failures the message is given up, and the person is told
//! in the app (a notice), as a shared chat's answer that could not be posted
//! is held for its asker. Nothing is retried every sweep for ever.
//!
//! Each message has a key, unique for its person on its channel: progress is
//! kept per (person, channel, key), so two people's messages never share one
//! record. `entry:<id>` for an entry of the person's channel conversation, `answer:<task>` for a Slack
//! mention's answer, `ask:<item>` and `settle:<item>` for an ask's message.

use super::{Binding, Change, Outbound};
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

/// Tries a message gets before it is given up.
pub const SEND_TRIES_MAX: u32 = 5;
/// How long after a failure a message is tried again.
pub const SEND_RETRY_AFTER_SECS: Duration = Duration::from_secs(60);
/// The notice's reason, for the app.
pub const NOTICE_REASON: &str = "channel_not_sent";

/// The key of an entry of the person's channel conversation.
pub fn entry_key(entry: &str) -> String {
    format!("entry:{entry}")
}

/// The key of a mention's answer.
pub fn answer_key(task: &str) -> String {
    format!("answer:{task}")
}

/// The key of an ask's message.
pub fn ask_key(item: &str) -> String {
    format!("ask:{item}")
}

/// The key of the outcome shown on an ask's message.
pub fn settle_key(item: &str) -> String {
    format!("settle:{item}")
}

/// How far one message got.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sending {
    pub person: String,
    /// Pieces sent, in order from the first.
    pub pieces: usize,
    pub failures: u32,
    pub last_failed: Option<DateTime<Utc>>,
    /// Why it was given up, once it was.
    pub gave_up: Option<String>,
}

/// Every message's progress on every channel, from the log.
#[derive(Clone, Debug, Default)]
pub struct Book {
    /// (person, channel, key) to how far it got.
    sending: BTreeMap<(String, String, String), Sending>,
    /// (person, channel) told that a message was given up, until one goes
    /// out again: told once, not once per message.
    told: BTreeSet<(String, String)>,
}

impl Book {
    pub fn apply(&mut self, c: &Change) {
        match c {
            Change::PieceSent { person, channel, key, piece } => {
                let s = self.entry(person, channel, key);
                s.pieces = s.pieces.max(piece + 1);
                self.told.remove(&(person.clone(), channel.clone()));
            }
            Change::SendFailed { person, channel, key, at, .. } => {
                let s = self.entry(person, channel, key);
                s.failures += 1;
                s.last_failed = Some(*at);
            }
            Change::SendGaveUp { person, channel, key, why, told, .. } => {
                self.entry(person, channel, key).gave_up = Some(why.clone());
                if *told {
                    self.told.insert((person.clone(), channel.clone()));
                }
            }
            _ => {}
        }
    }

    fn entry(&mut self, person: &str, channel: &str, key: &str) -> &mut Sending {
        self.sending.entry((person.to_string(), channel.to_string(), key.to_string())).or_insert_with(|| Sending { person: person.to_string(), ..Default::default() })
    }

    /// How far `person`'s message `key` on `channel` got, once it was tried.
    pub fn of(&self, person: &str, channel: &str, key: &str) -> Option<&Sending> {
        self.sending.get(&(person.to_string(), channel.to_string(), key.to_string()))
    }

    /// Whether `person`'s message `key` on `channel` was given up.
    pub fn gave_up(&self, person: &str, channel: &str, key: &str) -> bool {
        self.of(person, channel, key).is_some_and(|s| s.gave_up.is_some())
    }

    pub fn forget(&mut self, who: &crate::forget::Erased) {
        self.sending.retain(|_, s| !who.is(&s.person));
        self.told.retain(|(p, _)| !who.is(p));
    }
}

/// Where a message got to this time.
#[derive(Debug, PartialEq)]
pub enum Sent {
    /// Every piece went out.
    Done,
    /// Not all yet: it is tried again later.
    Waiting,
    /// Given up, for this reason.
    GaveUp(String),
}

/// What the person is told in the app when a message is given up.
pub struct Tell {
    pub summary: String,
    /// The task it was about, if any.
    pub task: Option<String>,
}

/// Whether `person`'s message `key` may be tried now: not given up, and not
/// within `SEND_RETRY_AFTER_SECS` of its last failure.
pub fn due(k: &Kernel, person: &str, channel: &str, key: &str, now: DateTime<Utc>) -> bool {
    k.read(|s| match s.channels.outbox.of(person, channel, key) {
        None => true,
        Some(m) if m.gave_up.is_some() => false,
        Some(m) => m.last_failed.is_none_or(|at| now >= at + chrono::Duration::seconds(SEND_RETRY_AFTER_SECS.as_secs() as i64)),
    })
}

/// Record that message `key` failed for `why`: it waits for its next try,
/// or, at `SEND_TRIES_MAX`, it is given up and `tell` goes to the person in
/// the same write (unless they were told already and nothing went out since).
pub async fn failed(k: &Arc<Kernel>, channel: &str, person: &str, key: &str, why: String, now: DateTime<Utc>, tell: Option<Tell>) -> Result<Sent> {
    let tries = k.read(|s| s.channels.outbox.of(person, channel, key).map_or(0, |m| m.failures)) + 1;
    let actor = format!("channel:{channel}");
    let failed = Change::SendFailed { person: person.into(), channel: channel.into(), key: key.into(), why: why.clone(), at: now };
    if tries < SEND_TRIES_MAX {
        k.emit(&actor, Ev::Channel(failed)).await?;
        return Ok(Sent::Waiting);
    }
    let tell = tell.filter(|_| !k.read(|s| s.channels.outbox.told.contains(&(person.to_string(), channel.to_string()))));
    let gave_up = Change::SendGaveUp { person: person.into(), channel: channel.into(), key: key.into(), why: why.clone(), told: tell.is_some(), at: now };
    let mut evs = vec![(actor.as_str(), Ev::Channel(failed)), (actor.as_str(), Ev::Channel(gave_up))];
    if let Some(t) = tell {
        let details = serde_json::json!({ "reason": NOTICE_REASON, "channel": channel, "why": why });
        evs.push(("kernel", k.notice_to(t.task, None, person.into(), t.summary, details)));
    }
    k.emit_all(evs).await?;
    tracing::warn!("{channel}: {key} for {person} was given up: {why}");
    Ok(Sent::GaveUp(why))
}

/// Send `text` as message `key` to `to` (in `thread` there, if any), from
/// the first piece not sent yet, recording each piece as it goes.
#[allow(clippy::too_many_arguments)]
pub async fn send(k: &Arc<Kernel>, out: &dyn Outbound, to: &Binding, thread: Option<&str>, key: &str, text: &str, now: DateTime<Utc>, tell: Option<Tell>) -> Result<Sent> {
    let channel = out.id();
    if let Some(why) = k.read(|s| s.channels.outbox.of(&to.person, channel, key).and_then(|m| m.gave_up.clone())) {
        return Ok(Sent::GaveUp(why));
    }
    if !due(k, &to.person, channel, key, now) {
        return Ok(Sent::Waiting);
    }
    let done = k.read(|s| s.channels.outbox.of(&to.person, channel, key).map_or(0, |m| m.pieces));
    for (piece, words) in out.pieces(text).iter().enumerate().skip(done) {
        if let Err(e) = out.say(to, thread, words).await {
            return failed(k, channel, &to.person, key, format!("{e:#}"), now, tell).await;
        }
        let c = Change::PieceSent { person: to.person.clone(), channel: channel.into(), key: key.into(), piece };
        k.emit(&format!("channel:{channel}"), Ev::Channel(c)).await?;
    }
    Ok(Sent::Done)
}

#[cfg(test)]
#[path = "outbox_tests.rs"]
mod tests;
