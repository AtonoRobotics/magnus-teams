//! "About you": the onboarding's screen of who the person is and what they
//! look after, saved where the app already keeps their own words
//! (decisions/2026-11-29-onboarding-gathers-context.md).
//!
//! - Their role, what they look after, up to three priorities and who they
//!   deal with most are memory facts in their voice ("My role: …"), each
//!   under its topic, so every personal run carries them
//!   (`memory_context.rs`). The topic is the field's marker: saving a field
//!   again replaces its facts (into the trash, as Forget does) and never
//!   adds a second one.
//! - How Magnus should work with them is one relationship note ("How to
//!   work with me: …"), in every run of theirs by code (`relationship.rs`).
//!
//! A proposal discovery made for one of these fields and the person edited
//! into it is marked kept by the same save.

use super::noticed::ANSWERING;
use crate::kernel::{new_id, Kernel};
use crate::memory_index::{same_fact, MAX_MEMORY_FACT_CHARS};
use crate::relationship::Edit;
use crate::tools::Label;
use serde::{Deserialize, Serialize};

/// The most priorities the screen keeps.
pub const MAX_PRIORITIES: usize = 3;
/// The longest "how to work with me" note: a few sentences.
pub const MAX_WORK_WITH_CHARS: usize = 500;
/// The relationship note's leading words, its marker.
pub const WORK_WITH: &str = "How to work with me: ";
/// What the kept proposals were kept into.
pub const KEPT_INTO: &str = "about_you";

/// Each fact field: its name on the wire, its memory topic (the same as
/// the noticed kind that proposes it), and the words a fact starts with.
const ROLE: (&str, &str, &str) = ("role", "role", "My role: ");
const LOOKS_AFTER: (&str, &str, &str) = ("looks_after", "responsibility", "I look after: ");
const PRIORITY: (&str, &str, &str) = ("priorities", "priority", "A priority now: ");
const DEALS_WITH: (&str, &str, &str) = ("deals_with", "contact", "I deal with most: ");

/// `GET /v1/onboarding/about`: the person's answers as saved, empty where
/// there is none.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct AboutYou {
    pub role: String,
    pub looks_after: String,
    pub priorities: Vec<String>,
    pub deals_with: String,
    pub work_with: String,
}

/// `PUT /v1/onboarding/about`: the fields to change (an empty one clears
/// it), and the proposals the person edited into them.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct AboutChange {
    pub role: Option<String>,
    pub looks_after: Option<String>,
    pub priorities: Option<Vec<String>>,
    pub deals_with: Option<String>,
    pub work_with: Option<String>,
    #[serde(default)]
    pub kept: Vec<String>,
}

/// Text on one line, trimmed.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A fact as its field shows it: without its leading words.
fn shown(fact: &str, prefix: &str) -> String {
    fact.strip_prefix(prefix).unwrap_or(fact).trim().to_string()
}

/// The facts a field's answer is saved as, or why it is too long.
fn facts_of(field: (&str, &str, &str), answers: &[String]) -> Result<Vec<String>, String> {
    let (name, _, prefix) = field;
    let room = MAX_MEMORY_FACT_CHARS - prefix.chars().count();
    answers
        .iter()
        .map(|a| one_line(a))
        .filter(|a| !a.is_empty())
        .map(|a| {
            let n = a.chars().count();
            if n > room {
                return Err(format!("{} is {n} characters; Magnus keeps each answer to one short sentence, at most {room}. Shorten it.", name.replace('_', " ")));
            }
            Ok(format!("{prefix}{a}"))
        })
        .collect()
}

impl Kernel {
    /// The person's About you answers, read from their facts and notes.
    pub async fn about_you(&self, person: &str) -> anyhow::Result<AboutYou> {
        let facts = self.remembered(person, |_| true).await?;
        let of = |(_, topic, prefix): (&str, &str, &str)| -> Vec<String> { facts.iter().filter(|f| f.topic.as_deref() == Some(topic)).map(|f| shown(&f.fact, prefix)).collect() };
        let (notes, _) = self.relationship(person).await?;
        Ok(AboutYou {
            role: of(ROLE).join("; "),
            looks_after: of(LOOKS_AFTER).join("; "),
            priorities: of(PRIORITY),
            deals_with: of(DEALS_WITH).join("; "),
            work_with: notes.iter().find_map(|n| n.strip_prefix(WORK_WITH)).unwrap_or_default().to_string(),
        })
    }

    /// Save the person's changed answers; one unchanged is left as it is.
    /// The `Err` is what to tell them: an answer too long, or too many.
    pub async fn set_about_you(&self, person: &str, change: AboutChange) -> anyhow::Result<Result<AboutYou, String>> {
        let single = |v: &Option<String>| v.as_ref().map(|v| vec![v.clone()]);
        let mut writes = vec![];
        for (field, answers) in
            [(ROLE, single(&change.role)), (LOOKS_AFTER, single(&change.looks_after)), (PRIORITY, change.priorities.clone()), (DEALS_WITH, single(&change.deals_with))]
        {
            let Some(answers) = answers else { continue };
            let facts = match facts_of(field, &answers) {
                Ok(f) => f,
                Err(why) => return Ok(Err(why)),
            };
            if field == PRIORITY && facts.len() > MAX_PRIORITIES {
                return Ok(Err(format!("give at most {MAX_PRIORITIES} priorities, the ones that matter most now")));
            }
            writes.push((field, facts));
        }
        let work_with = change.work_with.as_deref().map(one_line);
        if let Some(n) = work_with.as_ref().map(|w| w.chars().count()).filter(|n| *n > MAX_WORK_WITH_CHARS) {
            return Ok(Err(format!("how Magnus should work with you is {n} characters; keep it to {MAX_WORK_WITH_CHARS}")));
        }
        let _one = ANSWERING.lock().await;
        let now = self.about_you(person).await?;
        for ((_, topic, prefix), facts) in writes {
            let shown_now: Vec<String> = facts.iter().map(|f| shown(f, prefix)).collect();
            let current = match topic {
                "priority" => now.priorities.clone(),
                "role" => vec![now.role.clone()],
                "responsibility" => vec![now.looks_after.clone()],
                _ => vec![now.deals_with.clone()],
            };
            let current: Vec<String> = current.into_iter().filter(|c| !c.is_empty()).collect();
            if shown_now != current {
                self.write_facts(person, Some(topic), &facts, true).await?;
            }
        }
        if let Some(w) = work_with.filter(|w| *w != now.work_with) {
            let old = (!now.work_with.is_empty()).then(|| format!("{WORK_WITH}{}", now.work_with));
            let edit = match (old, w.is_empty()) {
                (Some(old), true) => Some(Edit::Remove(old)),
                (Some(old), false) => Some(Edit::Change(old, format!("{WORK_WITH}{w}"))),
                (None, false) => Some(Edit::Add(format!("{WORK_WITH}{w}"))),
                (None, true) => None,
            };
            if let Some(edit) = edit {
                if let Err(why) = self.relationship_edit(person, None, edit).await {
                    return Ok(Err(why));
                }
            }
        }
        self.mark_kept(person, &change.kept, KEPT_INTO).await?;
        Ok(Ok(self.about_you(person).await?))
    }

    /// Make `texts` facts of the person's under `topic`, as their own: each
    /// is the fact already remembered that says the same, or a new one.
    /// With `replace`, the topic's other facts go to the trash, as Forget
    /// sends them. The ids, in the order of `texts`.
    pub(super) async fn write_facts(&self, person: &str, topic: Option<&str>, texts: &[String], replace: bool) -> anyhow::Result<Vec<String>> {
        let known = self.remembered(person, |_| true).await?;
        let actor = format!("person:{person}");
        let (mut ids, mut evs) = (vec![], vec![]);
        // A replacing write keeps only a fact that says exactly this: a near
        // duplicate is the old answer it replaces ("… at Acme Berlin" for
        // "… at Acme Munich").
        let same = |t: &str, m: &str| if replace { one_line(t).eq_ignore_ascii_case(&one_line(m)) } else { same_fact(t, m) };
        for t in texts {
            if let Some(dup) = known.iter().find(|m| same(t, &m.fact) && (!replace || m.topic.as_deref() == topic)) {
                ids.push(dup.entry.id.clone());
                continue;
            }
            let id = new_id("mem");
            ids.push(id.clone());
            let fact = crate::events::MemoryPayload {
                id,
                person: person.into(),
                run: String::new(),
                fact: t.clone(),
                topic: topic.map(String::from),
                // The person's own words, as a fact they add is.
                label: Label::PRINCIPAL,
                sources: vec![],
                by: Some("person".into()),
            };
            evs.push((actor.as_str(), crate::events::Ev::Memory(fact)));
        }
        if !evs.is_empty() {
            self.emit_all(evs).await?;
        }
        if replace {
            for old in known.iter().filter(|m| m.topic.as_deref() == topic && !ids.contains(&m.entry.id)) {
                if self.trash(person, false, &old.entry.id).await?.is_err() {
                    tracing::warn!("could not put {}'s replaced fact {} in the trash", person, old.entry.id);
                }
            }
        }
        Ok(ids)
    }
}
