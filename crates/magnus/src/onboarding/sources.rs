//! What a "Magnus noticed" proposal rests on, each source checked against
//! what the discovery run read through the person's apps.
//!
//! Two kinds of source:
//!
//! - **A mail, event, document or item** (`handle` and `quote`): the object
//!   whose own id is `handle` in a read's result, holding `quote` verbatim
//!   but for case and spacing. What is inferred from these needs at least
//!   `MIN_NOTICED_SOURCES` of them: one mail is not a pattern.
//! - **A stated field** (`profile`, `field` and `quote`): a field of a
//!   profile, settings or directory read (`PROFILE_TOOLS`), such as a job
//!   title, Outlook's `working_hours` or a directory entry's department,
//!   whose value holds `quote`, or a typed value an app keeps
//!   (`STATED_FIELDS`, such as a Linear project's state). What the person
//!   or their organisation stated is not inferred, so one such source is
//!   enough. Free text, a Notion page's included, is an item, not a field.

use super::{MAX_NOTICED_QUOTE_CHARS, MAX_NOTICED_SOURCES, MAX_SOURCE_LABEL_CHARS, MIN_NOTICED_QUOTE_CHARS, MIN_NOTICED_SOURCES};
use crate::events::NoticedSource;
use crate::kernel::Kernel;
use crate::state::{Intent, ResultRec, Run};
use crate::tools::Risk;
use serde_json::Value;

/// The reads whose fields are stated, not inferred: a person's profile and
/// mailbox settings (`get_profile`), their organisation's directory
/// (`list_directory`), the people and contacts their mail app keeps
/// (`list_people`, `list_contacts`), an app's own account of who they are
/// (`get_me`, Slack's `lookup_user`, Shopify's `get-shop-info`), and an
/// app's own figures and statuses (Asana's `get_status_overview`, as its
/// projects' owners set them; Shopify's `run-analytics-query`, as its
/// store counts them).
pub const PROFILE_TOOLS: [&str; 19] = [
    "get_profile",
    "list_directory",
    "list_people",
    "list_contacts",
    "gmail_get_profile",
    "gmail_list_directory",
    "gmail_list_contacts",
    "outlook_get_profile",
    "outlook_list_people",
    "outlook_list_contacts",
    "get_me",
    "lookup_user",
    "get-shop-info",
    "get_status_overview",
    "run-analytics-query",
    "get_balance",
    "list_organisations",
    "get_profit_and_loss",
    "get_company_info",
];

/// Reads of which only some fields are stated, by app, read and field: the
/// typed values an app keeps, never its free text. Linear's projects keep
/// their state and progress, its groups their names.
pub const STATED_FIELDS: [(&str, &str, &[&str]); 4] = [
    ("linear", "list_projects", &["state", "progress"]),
    ("linear", "get_project", &["state", "progress"]),
    ("linear", "list_teams", &["name"]),
    ("linear", "get_team", &["name"]),
];

/// Whether the field `key` of a read is stated: any field of a profile,
/// settings or directory read, or a typed field `STATED_FIELDS` names.
fn is_stated(f: &crate::boundary::Facts, key: &str) -> bool {
    PROFILE_TOOLS.contains(&f.remote.as_str())
        || STATED_FIELDS.iter().any(|(app, read, fields)| f.app == *app && f.remote == *read && fields.iter().any(|k| k.eq_ignore_ascii_case(key)))
}

/// A text field, trimmed; empty when missing.
fn text(v: &Value, k: &str) -> String {
    v[k].as_str().map(str::trim).unwrap_or_default().to_string()
}

impl Kernel {
    /// The sources `given` to a proposal of `run`, each checked, or why
    /// they do not hold it up.
    pub(super) fn checked_sources(&self, run: &str, given: &[Value]) -> Result<Vec<NoticedSource>, String> {
        let r: Option<Run> = self.read(|s| s.runs.get(run).cloned());
        let Some(r) = r else { return Err("names a run that is gone.".into()) };
        if given.len() > MAX_NOTICED_SOURCES {
            return Err(format!("name at most {MAX_NOTICED_SOURCES} sources, the ones that show it best."));
        }
        let mut calls: Vec<&Intent> = r.intents.values().collect();
        calls.sort_by_key(|i| i.at);
        let reads: Vec<(&Intent, &ResultRec, crate::boundary::Facts)> = calls
            .into_iter()
            .filter_map(|i| {
                let res = r.results.get(&i.call_id).filter(|x| !x.is_error)?;
                let f = crate::boundary::facts(self, &i.tool).filter(|f| f.risk == Risk::Read && f.connector.is_some())?;
                Some((i, res, f))
            })
            .collect();
        let mut sources: Vec<NoticedSource> = vec![];
        let mut stated = false;
        for (n, src) in given.iter().enumerate().map(|(i, s)| (i + 1, s)) {
            let quote = text(src, "quote");
            let profile = text(src, "profile");
            let s = if profile.is_empty() {
                let handle = text(src, "handle");
                if handle.is_empty() {
                    return Err(format!("source {n} has no handle: the id of the mail or event you read it in (or, for a profile or settings field, profile, field and quote)."));
                }
                let q = quote.chars().count();
                if !(MIN_NOTICED_QUOTE_CHARS..=MAX_NOTICED_QUOTE_CHARS).contains(&q) {
                    return Err(format!(
                        "the quote of source {n} is the exact words it relies on, {MIN_NOTICED_QUOTE_CHARS} to {MAX_NOTICED_QUOTE_CHARS} characters, and this is {q}."
                    ));
                }
                held_in(&reads, &handle, &quote).map_err(|why| format!("source {n} {why}."))?
            } else {
                let field = text(src, "field");
                let q = quote.chars().count();
                if field.is_empty() || q == 0 || q > MAX_NOTICED_QUOTE_CHARS {
                    return Err(format!(
                        "source {n} names a profile: give the field you read (field) and its value as it stands there (quote, at most {MAX_NOTICED_QUOTE_CHARS} characters)."
                    ));
                }
                stated = true;
                stated_in(&reads, &profile, &field, &quote).map_err(|why| format!("source {n} {why}."))?
            };
            if sources.iter().any(|x| x.handle == s.handle) {
                return Err(format!("source {n} names {} again: each source is a different mail, event or field.", s.handle));
            }
            sources.push(s);
        }
        if !stated && sources.len() < MIN_NOTICED_SOURCES {
            return Err(format!(
                "a fact you infer needs at least {MIN_NOTICED_SOURCES} sources, each a different mail or event you read, and this has {}. Propose it only when more than one shows it, or when a profile or settings field states it.",
                sources.len()
            ));
        }
        Ok(sources)
    }
}

/// The mail or event `handle` in what the run read, with `quote` in it.
fn held_in(reads: &[(&Intent, &ResultRec, crate::boundary::Facts)], handle: &str, quote: &str) -> Result<NoticedSource, String> {
    let mut held = false;
    for (i, res, f) in reads {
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

/// The field `field` of a read of `tool` (a profile, settings or directory
/// read), holding `quote`. The handle it is kept under is `tool#field`. A
/// read the app answered with a want of access is an error result, so it
/// is no source.
fn stated_in(reads: &[(&Intent, &ResultRec, crate::boundary::Facts)], tool: &str, field: &str, quote: &str) -> Result<NoticedSource, String> {
    let mut read = false;
    let key = field.rsplit('.').next().unwrap_or(field);
    for (i, res, f) in reads.iter().filter(|(i, _, _)| i.tool == tool) {
        if !is_stated(f, key) {
            return Err(format!(
                "names {tool}'s {field}, which is not a stated field: only a profile, settings or directory read ({}) or a typed value such as a Linear project's state states one. Quote the item instead",
                PROFILE_TOOLS.join(", ")
            ));
        }
        read = true;
        let parsed = serde_json::from_str::<Value>(&res.text).ok();
        let mut texts = vec![];
        for v in parsed.iter().chain(res.data.iter()) {
            field_values(v, key, &mut texts);
        }
        if crate::commitments::quoted(quote, &texts) {
            let label = format!("{}: {field}", crate::connectors::title(&f.app));
            return Ok(NoticedSource {
                handle: format!("{tool}#{field}"),
                label: label.chars().take(MAX_SOURCE_LABEL_CHARS).collect(),
                quote: quote.into(),
                call: i.call_id.clone(),
            });
        }
    }
    Err(match read {
        true => format!("quotes a value that is not in the field {field} of {tool}: copy the field's value as it stands"),
        false => format!("names {tool}, which this run did not read: call it first, or quote a mail or event"),
    })
}

/// Every string under each key `key` (whatever its case) in `v`, and in
/// JSON an app wrapped as text.
fn field_values(v: &Value, key: &str, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                if k.eq_ignore_ascii_case(key) {
                    match x {
                        Value::Number(n) => out.push(n.to_string()),
                        Value::Bool(b) => out.push(b.to_string()),
                        _ => crate::commitments::strings(x, out),
                    }
                } else {
                    field_values(x, key, out);
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| field_values(x, key, out)),
        Value::String(s) if s.trim_start().starts_with(['{', '[']) => {
            if let Ok(inner) = serde_json::from_str::<Value>(s) {
                field_values(&inner, key, out);
            }
        }
        _ => {}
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
/// `iCalUID`, Asana's `gid` and the like, not one it refers to (`inReplyToId`).
fn is_id(key: &str) -> bool {
    const OWN: [&str; 6] = ["id", "messageid", "eventid", "uid", "icaluid", "gid"];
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
            // A document or a file: its name (a header's name is not one).
            if let Some(s) = o.get("name").filter(|_| !o.contains_key("value")).and_then(named) {
                return Some(s);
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
    use serde_json::json;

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
        // A document or a task is named by its name.
        let doc = json!({ "value": [{ "id": "d1", "name": "Q1 supplier review.docx" }] });
        assert_eq!(sources_in(&result(&doc.to_string(), None), "d1")[0].1.as_deref(), Some("Q1 supplier review.docx"));
    }

    /// A stated field is found by its key wherever it is, a nested object's
    /// strings included (Outlook's working_hours), and a number as written.
    #[test]
    fn a_field_is_read_by_its_key() {
        let me = json!({ "job_title": "Head of Purchasing", "time_zone": "W. Europe Standard Time", "working_hours": { "days": ["monday"], "start": "08:30:00.0000000", "end": "16:30:00.0000000", "time_zone": "W. Europe Standard Time" } });
        let mut out = vec![];
        field_values(&me, "Job_Title", &mut out);
        assert_eq!(out, vec!["Head of Purchasing".to_string()]);
        let mut out = vec![];
        field_values(&json!([{ "type": "text", "text": me.to_string() }]), "working_hours", &mut out);
        assert!(crate::commitments::quoted("08:30:00", &out), "{out:?}");
        let mut out = vec![];
        field_values(&json!({ "public_repos": 12 }), "public_repos", &mut out);
        assert_eq!(out, vec!["12".to_string()]);
    }
}
