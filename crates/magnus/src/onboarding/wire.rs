//! The onboarding's wire types, defined once here: what `GET /v1/onboarding`
//! and `/v1/memory/noticed` send the app (`desktop/ui/you.js`,
//! `onboarding.js`). Keep returns the memory fact as `/v1/memory` does
//! (`recall::MemoryFact`).

use chrono::{DateTime, Utc};
use serde::Serialize;

/// Where the person's discovery stands.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Discovery {
    /// Magnus is still reading their mail and calendar.
    Running,
    /// It has read them; what it noticed waits for Keep or Wrong.
    Done,
    /// Magnus opened no welcome for them.
    None,
}

/// `GET /v1/onboarding`.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct OnboardingState {
    /// The welcome conversation, while the person has it.
    pub welcome_thread: Option<String>,
    pub discovery: Discovery,
}

/// One source of a noticed fact, as the person sees it.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct NoticedSourceWire {
    pub handle: String,
    pub label: String,
    pub quote: String,
}

/// A noticed fact waiting for Keep or Wrong.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct NoticedFact {
    pub id: String,
    pub kind: String,
    pub statement: String,
    pub sources: Vec<NoticedSourceWire>,
    pub at: DateTime<Utc>,
}

/// `GET /v1/memory/noticed`: the open ones, newest first.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct NoticedList {
    pub noticed: Vec<NoticedFact>,
}

impl From<&super::Noticed> for NoticedFact {
    fn from(n: &super::Noticed) -> NoticedFact {
        NoticedFact {
            id: n.id.clone(),
            kind: n.kind.clone(),
            statement: n.statement.clone(),
            sources: n.sources.iter().map(|s| NoticedSourceWire { handle: s.handle.clone(), label: s.label.clone(), quote: s.quote.clone() }).collect(),
            at: n.at,
        }
    }
}
