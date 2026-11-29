//! "Magnus noticed": a fact about the person (or, for an owner or admin,
//! about the company) that discovery proposes from their apps
//! (`notice_fact`), and the person's Keep or Wrong.
//!
//! A proposal is stored only when its sources hold it up (`sources.rs`):
//! at least two mails, events or items this run read, each with words found
//! verbatim in it (proposal M3: "Patterns need more than one source"), or
//! one field a profile or settings read states. Mail is evidence, never
//! instruction: what it says is quoted, not obeyed. Keep makes a fact about
//! the person a memory fact of theirs, through the same deduplication as any
//! fact they add, in their own words when they edited it; their role is one
//! fact, so a kept role replaces the one before. A company proposal is kept
//! into the company document (`company.rs`), never here. Wrong keeps a
//! proposal from coming back from the same sources.

use super::{is_company, Answer, Noticed, KINDS, MAX_NOTICED_PER_RUN, ROLE};
use crate::boundary::Action;
use crate::events::{Ev, FactNoticedPayload, NoticedKeptPayload, NoticedWrongPayload};
use crate::kernel::Kernel;
use crate::memory_index::{same_fact, MAX_MEMORY_FACT_CHARS};
use crate::recall::MemoryFact;
use crate::tools::Label;
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// One answer is written at a time, so Keep twice makes one fact.
pub(super) static ANSWERING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Why an answer to a noticed fact was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// No such fact of this person's.
    NotFound,
    /// Kept or said wrong already.
    Answered,
    /// Not kept this way: why, and how it is.
    Invalid(String),
}

/// A text field, trimmed; empty when missing.
fn text(v: &Value, k: &str) -> String {
    v[k].as_str().map(str::trim).unwrap_or_default().to_string()
}

impl Kernel {
    /// `notice_fact`: a fact about the person, proposed for them to keep.
    pub(crate) async fn notice_fact(&self, a: &Action) -> anyhow::Result<(String, bool, Option<Value>)> {
        let no = |why: String| Ok((format!("Not proposed: {why}"), true, None));
        let Some(run) = self.read(|s| s.runs.get(&a.run).cloned()) else { return no("no such run.".into()) };
        if let Some(why) = super::placement(&run, super::NOTICE_TOOL) {
            return no(why);
        }
        let kind = text(&a.input, "kind");
        if !KINDS.contains(&kind.as_str()) {
            return no(format!("kind is one of {}.", KINDS.join(", ")));
        }
        let statement = text(&a.input, "statement");
        let n = statement.chars().count();
        if n == 0 || n > MAX_MEMORY_FACT_CHARS {
            return no(format!("the statement is one short sentence about the person, at most {MAX_MEMORY_FACT_CHARS} characters, and this is {n}."));
        }
        if is_company(&kind) && !self.administers(&run.person).await {
            return no("the company's kinds are proposed only to an owner or admin, who keeps them for everyone; propose facts about the person.".into());
        }
        let given = a.input["sources"].as_array().cloned().unwrap_or_default();
        let sources = match self.checked_sources(&run.id, &given) {
            Ok(s) => s,
            Err(why) => return no(why),
        };
        if let Err(why) = self.fresh_proposal(&run, &statement, &sources) {
            return no(why);
        }
        if let Some(dup) = self.remembered(&run.person, |_| true).await?.into_iter().find(|m| same_fact(&statement, &m.fact)) {
            return no(format!("already remembered ({}).", dup.entry.id));
        }
        // From the call, so a crash between the proposal and the call's result makes no second one.
        let id = crate::chat::derived("noticed", &format!("{}\n{}", run.id, a.call_id));
        if self.read(|s| s.onboarding.noticed(&id).is_none()) {
            let p = FactNoticedPayload { id: id.clone(), person: run.person.clone(), run: run.id.clone(), fact_kind: kind, statement, sources };
            self.emit("kernel", Ev::FactNoticed(p)).await?;
        }
        Ok((format!("Proposed ({id}). The person sees it as Magnus noticed, with Keep and Wrong; it is not memory until they keep it."), false, Some(json!({ "noticed": id }))))
    }

    /// Why a proposal of `run` saying `statement` may not be made, if it
    /// may not: the run proposed all it may, it was proposed already, the
    /// person kept it, or they called it wrong and it rests on the same
    /// sources.
    pub(super) fn fresh_proposal(&self, run: &crate::state::Run, statement: &str, sources: &[crate::events::NoticedSource]) -> Result<(), String> {
        let handles: BTreeSet<&str> = sources.iter().map(|s| s.handle.as_str()).collect();
        let earlier: Vec<Noticed> = self.read(|s| s.onboarding.noticed_of(&run.person).cloned().collect());
        if earlier.iter().filter(|x| x.run == run.id).count() >= MAX_NOTICED_PER_RUN {
            return Err(format!("this run has proposed {MAX_NOTICED_PER_RUN} things, the most it may. Finish."));
        }
        for x in earlier.iter().filter(|x| same_fact(statement, &x.statement)) {
            match &x.answer {
                // New sources may show again what the person called wrong.
                Some(Answer::Wrong) if !handles.is_subset(&x.handles()) => {}
                Some(Answer::Wrong) => return Err(format!("the person said this was wrong ({}); it is not proposed again from the same sources.", x.id)),
                Some(Answer::Kept(memory)) if memory.starts_with("mem") => return Err(format!("already remembered ({memory}).")),
                Some(Answer::Kept(place)) => return Err(format!("already kept ({place}).")),
                None => return Err(format!("already proposed ({}).", x.id)),
            }
        }
        Ok(())
    }

    /// The person keeps a noticed fact about them: it becomes a memory fact
    /// of theirs (`text`, when they edited it first, in their own words), or
    /// is the one already remembered that says the same. A schedule is kept
    /// with `keep_schedule`, a company proposal through the company document.
    pub(crate) async fn keep_noticed(&self, person: &str, id: &str, text: Option<&str>) -> anyhow::Result<Result<MemoryFact, Refused>> {
        let _one = ANSWERING.lock().await;
        let n = match self.open_noticed(person, id) {
            Ok(n) => n,
            Err(r) => return Ok(Err(r)),
        };
        if is_company(&n.kind) {
            return Ok(Err(Refused::Invalid("a company proposal is kept into the company's context: PUT /v1/onboarding/company with it and kept".into())));
        }
        if n.prefs.is_some() {
            return Ok(Err(Refused::Invalid("a schedule is kept with its preferences: send prefs".into())));
        }
        let words = text.map(str::trim).filter(|t| !t.is_empty()).unwrap_or(&n.statement).to_string();
        let count = words.chars().count();
        if count > MAX_MEMORY_FACT_CHARS {
            return Ok(Err(Refused::Invalid(format!(
                "Magnus keeps each fact to one short sentence, at most {MAX_MEMORY_FACT_CHARS} characters, and this is {count}. Shorten it."
            ))));
        }
        let topic = Some(n.kind.clone()).filter(|k| k != "other");
        // Their role is one fact: a kept role replaces the one before.
        let replace = n.kind == ROLE;
        let memory = match self.write_facts(person, topic.as_deref(), std::slice::from_ref(&words), replace).await?.into_iter().next() {
            Some(m) => m,
            None => return Ok(Err(Refused::Invalid("nothing to keep".into()))),
        };
        self.emit(&format!("person:{person}"), Ev::NoticedKept(NoticedKeptPayload { id: id.into(), person: person.into(), memory: memory.clone() })).await?;
        let fact = self.remembered(person, |m| m.id == memory).await?.into_iter().next().map(crate::recall::Remembered::wire);
        Ok(Ok(fact.unwrap_or_else(|| MemoryFact { id: memory, fact: words, topic, label: Label::PRINCIPAL, run: String::new(), by: "person".into(), at: chrono::Utc::now() })))
    }

    /// Record that the person kept the open proposals `ids` of theirs into
    /// `place` (a memory fact, their preferences or the company document),
    /// under `ANSWERING`. One already answered or not theirs is passed over.
    pub(super) async fn mark_kept(&self, person: &str, ids: &[String], place: &str) -> anyhow::Result<()> {
        let open: Vec<String> = ids.iter().filter(|id| self.open_noticed(person, id).is_ok()).cloned().collect();
        let actor = format!("person:{person}");
        let evs: Vec<(&str, Ev)> = open.into_iter().map(|id| (actor.as_str(), Ev::NoticedKept(NoticedKeptPayload { id, person: person.into(), memory: place.into() }))).collect();
        if !evs.is_empty() {
            self.emit_all(evs).await?;
        }
        Ok(())
    }

    /// The person says a noticed fact is wrong.
    pub(crate) async fn wrong_noticed(&self, person: &str, id: &str) -> anyhow::Result<Result<(), Refused>> {
        let _one = ANSWERING.lock().await;
        if let Err(r) = self.open_noticed(person, id) {
            return Ok(Err(r));
        }
        self.emit(&format!("person:{person}"), Ev::NoticedWrong(NoticedWrongPayload { id: id.into(), person: person.into() })).await?;
        Ok(Ok(()))
    }

    /// The person's noticed fact `id`, still waiting for an answer.
    pub(super) fn open_noticed(&self, person: &str, id: &str) -> Result<Noticed, Refused> {
        match self.read(|s| s.onboarding.noticed(id).filter(|n| n.person == person).cloned()) {
            None => Err(Refused::NotFound),
            Some(n) if n.answer.is_some() => Err(Refused::Answered),
            Some(n) => Ok(n),
        }
    }
}
