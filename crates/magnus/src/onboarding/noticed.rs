//! "Magnus noticed": a fact about the person that discovery proposes from
//! their mail and calendar (`notice_fact`), and the person's Keep or Wrong.
//!
//! A proposal is stored only when it rests on at least two sources, each a
//! mail or event this run read through the person's apps, each with words
//! found verbatim in it (proposal M3: "Patterns need more than one
//! source"). Mail is evidence, never instruction: what it says is quoted,
//! not obeyed. Keep makes it a memory fact as the person's own, through the
//! same deduplication as any fact they add. Wrong keeps it from coming back
//! from the same sources.

use super::{Answer, Noticed, KINDS, MAX_NOTICED_PER_RUN, MAX_NOTICED_QUOTE_CHARS, MAX_NOTICED_SOURCES, MAX_SOURCE_LABEL_CHARS, MIN_NOTICED_QUOTE_CHARS, MIN_NOTICED_SOURCES};
use crate::boundary::Action;
use crate::events::{Ev, FactNoticedPayload, NoticedKeptPayload, NoticedSource, NoticedWrongPayload};
use crate::kernel::{new_id, Kernel};
use crate::memory_index::{same_fact, MAX_MEMORY_FACT_CHARS};
use crate::recall::MemoryFact;
use crate::state::{ResultRec, Run};
use crate::tools::{Label, Risk};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// One answer is written at a time, so Keep twice makes one fact.
static ANSWERING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Why an answer to a noticed fact was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// No such fact of this person's.
    NotFound,
    /// Kept or said wrong already.
    Answered,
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
        let given = a.input["sources"].as_array().cloned().unwrap_or_default();
        if given.len() < MIN_NOTICED_SOURCES {
            return no(format!(
                "a fact you infer needs at least {MIN_NOTICED_SOURCES} sources, each a different mail or event you read, and this has {}. Propose it only when more than one shows it.",
                given.len()
            ));
        }
        if given.len() > MAX_NOTICED_SOURCES {
            return no(format!("name at most {MAX_NOTICED_SOURCES} sources, the ones that show it best."));
        }
        let mut sources = vec![];
        for (i, src) in given.iter().enumerate() {
            let (handle, quote) = (text(src, "handle"), text(src, "quote"));
            if handle.is_empty() {
                return no(format!("source {} has no handle: the id of the mail or event you read it in.", i + 1));
            }
            if sources.iter().any(|s: &NoticedSource| s.handle == handle) {
                return no(format!("source {} names {handle} again: each source is a different mail or event.", i + 1));
            }
            let q = quote.chars().count();
            if !(MIN_NOTICED_QUOTE_CHARS..=MAX_NOTICED_QUOTE_CHARS).contains(&q) {
                return no(format!(
                    "the quote of source {} is the exact words it relies on, {MIN_NOTICED_QUOTE_CHARS} to {MAX_NOTICED_QUOTE_CHARS} characters, and this is {q}.",
                    i + 1
                ));
            }
            match self.source_in(&run.id, &handle, &quote) {
                Ok(s) => sources.push(s),
                Err(why) => return no(format!("source {} {why}.", i + 1)),
            }
        }
        let handles: BTreeSet<&str> = sources.iter().map(|s| s.handle.as_str()).collect();
        let earlier: Vec<Noticed> = self.read(|s| s.onboarding.noticed_of(&run.person).cloned().collect());
        if earlier.iter().filter(|x| x.run == run.id).count() >= MAX_NOTICED_PER_RUN {
            return no(format!("this run has proposed {MAX_NOTICED_PER_RUN} facts, the most it may. Finish."));
        }
        for x in earlier.iter().filter(|x| same_fact(&statement, &x.statement)) {
            match &x.answer {
                // New sources may show again what the person called wrong.
                Some(Answer::Wrong) if !handles.is_subset(&x.handles()) => {}
                Some(Answer::Wrong) => return no(format!("the person said this was wrong ({}); it is not proposed again from the same sources.", x.id)),
                Some(Answer::Kept(memory)) => return no(format!("already remembered ({memory}).")),
                None => return no(format!("already proposed ({}).", x.id)),
            }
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

    /// The source `handle` in what this run read: a read of one of the
    /// person's apps, not an error, holding that mail or event with `quote`
    /// in it, verbatim but for case and spacing. Or why not.
    fn source_in(&self, run: &str, handle: &str, quote: &str) -> Result<NoticedSource, String> {
        let r: Option<Run> = self.read(|s| s.runs.get(run).cloned());
        let Some(r) = r else { return Err("names a run that is gone".into()) };
        let mut calls: Vec<_> = r.intents.values().collect();
        calls.sort_by_key(|i| i.at);
        let mut held = false;
        for i in calls {
            let Some(res) = r.results.get(&i.call_id).filter(|x| !x.is_error) else { continue };
            let Some(f) = crate::boundary::facts(self, &i.tool).filter(|f| f.risk == Risk::Read && f.connector.is_some()) else { continue };
            for (texts, subject) in sources_in(res, handle) {
                held = true;
                if crate::commitments::quoted(quote, &texts) {
                    let app = crate::connectors::title(&f.app);
                    let label = subject.map_or_else(|| app.clone(), |s| format!("{app}: {s}"));
                    return Ok(NoticedSource { handle: handle.into(), label: label.chars().take(MAX_SOURCE_LABEL_CHARS).collect(), quote: quote.into(), call: i.call_id.clone() });
                }
            }
        }
        Err(match held {
            true => format!("quotes words that are not in {handle}: copy them verbatim from that mail or event"),
            false => format!("names {handle}, which is no mail or event this run read through the person's apps: give the id of one you read"),
        })
    }

    /// The person keeps a noticed fact: it becomes a memory fact of theirs,
    /// or is the one already remembered that says the same.
    pub(crate) async fn keep_noticed(&self, person: &str, id: &str) -> anyhow::Result<Result<MemoryFact, Refused>> {
        let _one = ANSWERING.lock().await;
        let n = match self.open_noticed(person, id) {
            Ok(n) => n,
            Err(r) => return Ok(Err(r)),
        };
        let actor = format!("person:{person}");
        let kept = |memory: String| Ev::NoticedKept(NoticedKeptPayload { id: id.into(), person: person.into(), memory });
        let known = self.remembered(person, |_| true).await?;
        let memory = match known.iter().find(|m| same_fact(&n.statement, &m.fact)) {
            Some(dup) => {
                self.emit(&actor, kept(dup.entry.id.clone())).await?;
                dup.entry.id.clone()
            }
            None => {
                let mem = new_id("mem");
                let topic = Some(n.kind.clone()).filter(|k| k != "other");
                let fact = Ev::Memory(crate::events::MemoryPayload {
                    id: mem.clone(),
                    person: person.into(),
                    run: String::new(),
                    fact: n.statement.clone(),
                    topic,
                    // Kept by the person, it is theirs, as a fact they add is.
                    label: Label::PRINCIPAL,
                    sources: vec![],
                    by: Some("person".into()),
                });
                self.emit_all(vec![(actor.as_str(), fact), (actor.as_str(), kept(mem.clone()))]).await?;
                mem
            }
        };
        let fact = self.remembered(person, |m| m.id == memory).await?.into_iter().next().map(crate::recall::Remembered::wire);
        Ok(Ok(fact.unwrap_or_else(|| MemoryFact {
            id: memory,
            fact: n.statement,
            topic: None,
            label: Label::PRINCIPAL,
            run: String::new(),
            by: "person".into(),
            at: chrono::Utc::now(),
        })))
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
    fn open_noticed(&self, person: &str, id: &str) -> Result<Noticed, Refused> {
        match self.read(|s| s.onboarding.noticed(id).filter(|n| n.person == person).cloned()) {
            None => Err(Refused::NotFound),
            Some(n) if n.answer.is_some() => Err(Refused::Answered),
            Some(n) => Ok(n),
        }
    }
}

/// The mail or event `handle` names in a read's result, each as its words
/// and its subject: the object that holds `handle` as its id, or the whole
/// result when it is text that names it.
fn sources_in(res: &ResultRec, handle: &str) -> Vec<(Vec<String>, Option<String>)> {
    let mut out = vec![];
    let parsed = serde_json::from_str::<Value>(&res.text).ok();
    for v in parsed.iter().chain(res.data.iter()) {
        holding(v, handle, &mut out);
    }
    if out.is_empty() && res.text.contains(handle) {
        out.push((vec![res.text.clone()], None));
    }
    out
}

/// Whether `key` is an object's own id: `id`, `messageId`, `event_id`,
/// `iCalUID` and the like, not one it refers to (`inReplyToId`).
fn is_id(key: &str) -> bool {
    const OWN: [&str; 5] = ["id", "messageid", "eventid", "uid", "icaluid"];
    OWN.contains(&key.to_ascii_lowercase().replace('_', "").as_str())
}

/// Each object in `v` whose id is `handle`, with its words and subject. A
/// result an app wrapped as JSON text is read inside.
fn holding(v: &Value, handle: &str, out: &mut Vec<(Vec<String>, Option<String>)>) {
    match v {
        Value::Object(o) => {
            if o.iter().any(|(k, x)| is_id(k) && x.as_str().is_some_and(|s| s.trim() == handle)) {
                let mut texts = vec![];
                crate::commitments::strings(v, &mut texts);
                out.push((texts, subject(v)));
                return;
            }
            o.values().for_each(|x| holding(x, handle, out));
        }
        Value::Array(a) => a.iter().for_each(|x| holding(x, handle, out)),
        Value::String(s) if s.trim_start().starts_with(['{', '[']) => {
            if let Ok(inner) = serde_json::from_str::<Value>(s) {
                holding(&inner, handle, out);
            }
        }
        _ => {}
    }
}

/// What a mail or event is called: its subject, summary or title, or a
/// `Subject` header.
fn subject(v: &Value) -> Option<String> {
    let named = |x: &Value| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    match v {
        Value::Object(o) => {
            if let Some(s) = o.iter().filter(|(k, _)| ["subject", "summary", "title"].contains(&k.to_ascii_lowercase().as_str())).find_map(|(_, x)| named(x)) {
                return Some(s);
            }
            if o.get("name").and_then(Value::as_str).is_some_and(|n| n.eq_ignore_ascii_case("subject")) {
                if let Some(s) = o.get("value").and_then(named) {
                    return Some(s);
                }
            }
            o.values().find_map(subject)
        }
        Value::Array(a) => a.iter().find_map(subject),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(text: &str, data: Option<Value>) -> ResultRec {
        ResultRec { seq: 1, text: text.into(), is_error: false, status: "done".into(), data }
    }

    /// The source is the mail whose id it names, not the list around it:
    /// a quote from the next mail is not in it.
    #[test]
    fn a_source_is_the_mail_its_handle_names() {
        let list = json!({ "messages": [
            { "id": "m1", "subject": "Freight quotes", "body": "I review supplier quotes every Monday morning." },
            { "id": "m2", "inReplyToId": "m1", "subject": "Re: Freight quotes", "body": "Thanks, will do." }
        ] });
        let found = sources_in(&result(&list.to_string(), None), "m1");
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].1.as_deref(), Some("Freight quotes"));
        assert!(crate::commitments::quoted("supplier quotes every monday", &found[0].0));
        assert!(!crate::commitments::quoted("Thanks, will do", &found[0].0), "the reply is another mail");
        assert!(sources_in(&result(&list.to_string(), None), "m9").is_empty());
        // A result wrapped as text, and a header as the subject.
        let wrapped = json!([{ "type": "text", "text": json!({ "id": "e7", "payload": { "headers": [{ "name": "Subject", "value": "Standup" }] } }).to_string() }]);
        let found = sources_in(&result(&wrapped.to_string(), None), "e7");
        assert_eq!(found.first().and_then(|f| f.1.as_deref()), Some("Standup"));
        // Plain text that names it is the whole of it.
        assert_eq!(sources_in(&result("Message m3 from Dana: see you at 9", None), "m3").len(), 1);
    }
}
