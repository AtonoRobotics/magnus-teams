//! Artifacts: documents Magnus makes and keeps for a person
//! (decisions/2026-12-05-artifacts.md). An artifact's source is the text an
//! answer is, Markdown with `magnus-ui` blocks, so the model writes no new
//! format and the app draws it with the renderer answers use. Every change
//! is a version, made on a base version: one on an older base merges with
//! what landed since by paragraph (`shared::coedit::merge`), and one that
//! conflicts lands nowhere and says where.

pub(crate) mod exports;
pub(crate) mod ooxml;
mod outline;
mod page;
mod routes;
mod store;
#[cfg(test)]
mod tests;
mod tool;

pub use routes::router;
pub use store::{Write, Wrote};
pub use tool::{specs, ACTIONS, CREATE, EXPORT, LIST, READ};

use crate::tools::Label;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The most an artifact's source may hold: about 120 pages of prose.
pub const MAX_ARTIFACT_BYTES: usize = 512 * 1024;
/// The most a title may hold.
pub const MAX_TITLE_CHARS: usize = 200;

/// What an artifact is. A document today; slides, designs and apps follow.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Doc,
}

/// What happened to an artifact. The title and text are content
/// (`events_content`), the person's own, and go when they are erased.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    Made {
        id: String,
        person: String,
        /// Stored as `type`: an event's `kind` is the log's own.
        #[serde(default, rename = "type")]
        kind: Kind,
        #[serde(default)]
        title: String,
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
        /// What the writer had read: a run's taint, or clean for the person.
        #[serde(default)]
        label: Label,
        /// Where private data in it came from (a run's `private_from`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sources: Vec<String>,
        at: DateTime<Utc>,
    },
    /// Version `version`, made on `base`. A title is set only when it changed.
    Edited {
        id: String,
        person: String,
        version: u32,
        base: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<String>,
        #[serde(default)]
        label: Label,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sources: Vec<String>,
        at: DateTime<Utc>,
    },
    Deleted {
        id: String,
        person: String,
        at: DateTime<Utc>,
    },
    /// It went with a shared chat: the members of `workspace` open it and
    /// edit it as co-editors. `person` is its owner, who shared it.
    Shared {
        id: String,
        workspace: String,
        person: String,
        at: DateTime<Utc>,
    },
}

/// One version: where its event is, so its text can be read back, and who made it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Mark {
    pub number: u32,
    pub base: u32,
    #[serde(skip)]
    pub seq: i64,
    /// Who wrote it: the owner, or a co-editor of a shared one.
    #[serde(skip)]
    pub by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    pub at: DateTime<Utc>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Artifact {
    pub id: String,
    #[serde(skip)]
    pub person: String,
    pub kind: Kind,
    pub title: String,
    #[serde(skip)]
    pub text: String,
    /// The head: the last version's number. The first is 1.
    pub version: u32,
    pub made: DateTime<Utc>,
    pub changed: DateTime<Utc>,
    #[serde(skip)]
    pub versions: Vec<Mark>,
    /// Everything any version's writer had read, joined: an edit never
    /// cleans what an earlier writer brought in.
    #[serde(skip)]
    pub label: Label,
    #[serde(skip)]
    pub sources: BTreeSet<String>,
    /// The shared spaces it went to with a chat: their members co-edit it.
    #[serde(skip)]
    pub shared: BTreeSet<String>,
}

impl Artifact {
    /// Whether anyone but `person` wrote a version of it.
    pub fn written_by_others(&self, person: &str) -> bool {
        self.versions.iter().any(|m| m.by != person)
    }
}

#[derive(Default, Clone, Debug)]
pub struct Ledger {
    by_id: BTreeMap<String, Artifact>,
}

impl Ledger {
    pub fn apply(&mut self, c: &Change, seq: i64) {
        match c {
            Change::Made { id, person, kind, title, text, run, label, sources, at } => {
                let mark = Mark { number: 1, base: 0, seq, by: person.clone(), run: run.clone(), at: *at };
                let a = Artifact {
                    id: id.clone(),
                    person: person.clone(),
                    kind: *kind,
                    title: title.clone(),
                    text: text.clone(),
                    version: 1,
                    made: *at,
                    changed: *at,
                    versions: vec![mark],
                    label: *label,
                    sources: sources.iter().cloned().collect(),
                    shared: BTreeSet::new(),
                };
                self.by_id.insert(id.clone(), a);
            }
            Change::Edited { id, person, version, base, title, text, run, label, sources, at } => {
                let Some(a) = self.by_id.get_mut(id) else { return };
                a.label = a.label.join(*label);
                a.sources.extend(sources.iter().cloned());
                a.versions.push(Mark { number: *version, base: *base, seq, by: person.clone(), run: run.clone(), at: *at });
                a.version = *version;
                a.text = text.clone();
                a.changed = *at;
                if let Some(t) = title {
                    a.title = t.clone();
                }
            }
            Change::Deleted { id, .. } => {
                self.by_id.remove(id);
            }
            Change::Shared { id, workspace, .. } => {
                if let Some(a) = self.by_id.get_mut(id) {
                    a.shared.insert(workspace.clone());
                }
            }
        }
    }

    /// The artifacts any of whose versions `runs` wrote: what a chat made.
    pub fn written_in<'a>(&'a self, runs: &'a BTreeSet<String>) -> impl Iterator<Item = &'a Artifact> + 'a {
        self.by_id.values().filter(|a| a.versions.iter().any(|m| m.run.as_ref().is_some_and(|r| runs.contains(r))))
    }

    /// The artifacts a run made or changed, each with the version it left
    /// it at, for the cards its answer shows.
    pub fn cards(&self, run: &str) -> Vec<serde_json::Value> {
        let left = |a: &Artifact| a.versions.iter().rev().find(|m| m.run.as_deref() == Some(run)).map(|m| m.number);
        self.by_id.values().filter_map(|a| left(a).map(|n| serde_json::json!({ "id": a.id, "title": a.title, "version": n }))).collect()
    }
}

impl crate::state::State {
    /// Artifact `id` as `person` may open it: theirs, or shared into a space
    /// they are a member of. Nobody else's is ever found by them.
    pub fn artifact(&self, person: &str, id: &str) -> Option<&Artifact> {
        self.artifacts.by_id.get(id).filter(|a| self.may_open_artifact(person, a))
    }

    /// The artifacts `person` may open, the last changed first.
    pub fn artifacts_of(&self, person: &str) -> Vec<&Artifact> {
        let mut v: Vec<&Artifact> = self.artifacts.by_id.values().filter(|a| self.may_open_artifact(person, a)).collect();
        v.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.id.cmp(&b.id)));
        v
    }

    fn may_open_artifact(&self, person: &str, a: &Artifact) -> bool {
        a.person == person || a.shared.iter().any(|w| self.shared.workspace(w).is_some_and(|w| w.members.contains_key(person)))
    }
}

impl crate::forget::Forget for Ledger {
    fn forget(&mut self, who: &crate::forget::Erased) {
        self.by_id.retain(|_, a| a.person != who.person);
    }
}
