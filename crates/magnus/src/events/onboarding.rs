//! The onboarding's event payloads (decisions/2026-11-28-learn-about-you.md):
//! the welcome conversation Magnus opened at a person's first sign-in, and
//! the "Magnus noticed" facts it proposed from their mail and calendar,
//! with the person's Keep or Wrong.
//!
//! A proposal is not memory. It is its own kind, never loaded into a run's
//! context and never found by `memory_search`; only Keep writes a memory
//! (`Ev::Memory`), as the person's own. Its statement and its sources'
//! quotes are content (`events::CONTENT`), deleted with the person.

use serde::{Deserialize, Serialize};

/// Magnus opened the person's welcome conversation: its chat turn
/// (`task`) in `thread`. `reads`: a mail or calendar app was connected then.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WelcomeOpenedPayload {
    pub person: String,
    pub thread: String,
    pub task: String,
    #[serde(default)]
    pub reads: bool,
}

/// One place a noticed fact rests on: a mail or calendar event the run
/// read (`handle`, its id there), the words in it the fact relies on
/// (`quote`, found verbatim in it), and how it is named to the person.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NoticedSource {
    pub handle: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub quote: String,
    /// The tool call whose result held it.
    #[serde(default)]
    pub call: String,
}

/// Magnus proposed a fact about the person from what it read: shown as
/// "Magnus noticed" until they keep it or say it is wrong.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FactNoticedPayload {
    pub id: String,
    pub person: String,
    pub run: String,
    /// role, working_pattern, priority, preference, style or other.
    pub fact_kind: String,
    #[serde(default)]
    pub statement: String,
    #[serde(default)]
    pub sources: Vec<NoticedSource>,
}

/// The person kept a noticed fact: `memory` is the fact it became, or the
/// one already remembered that says the same.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NoticedKeptPayload {
    pub id: String,
    pub person: String,
    pub memory: String,
}

/// The person said a noticed fact is wrong: it is not proposed again from
/// the same sources.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NoticedWrongPayload {
    pub id: String,
    pub person: String,
}

/// Magnus proposed, from what it read, how the person works: typed
/// preference values (`scheduling::Proposed`: time zone, working hours,
/// scheduling) with the sources they rest on, and how they read
/// (`statement`). Keep writes them as the person's preferences.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ScheduleNoticedPayload {
    pub id: String,
    pub person: String,
    pub run: String,
    #[serde(default)]
    pub statement: String,
    #[serde(default)]
    pub prefs: serde_json::Value,
    #[serde(default)]
    pub sources: Vec<NoticedSource>,
}
