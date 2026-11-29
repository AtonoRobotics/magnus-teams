//! The onboarding's wire types, defined once here: what `GET /v1/onboarding`
//! and `/v1/memory/noticed` send the app (`desktop/ui/you.js`,
//! `onboarding.js`, `onboarding-context.js`). Keep returns the memory fact
//! as `/v1/memory` does (`recall::MemoryFact`), or the preferences a kept
//! schedule wrote. About you and the company's context are in `about.rs`
//! and `company.rs`.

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
    /// The caller is an owner or admin and the company's context is empty:
    /// the onboarding asks them for it ("Your company").
    pub company_due: bool,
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
    /// A schedule's typed preference values, which Keep writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefs: Option<serde_json::Value>,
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
            prefs: n.prefs.clone(),
        }
    }
}
