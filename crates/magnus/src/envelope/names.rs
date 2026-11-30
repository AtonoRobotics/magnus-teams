//! Names the person wrote, resolved in their own data (2026-11-30, the
//! envelope resolves names the person wrote).
//!
//! An envelope keeps a person's name they wrote themselves (in the request,
//! or earlier in the same conversation) beside the addresses they wrote.
//! When a write goes to an address outside the envelope, the gate asks the
//! app it writes through who that name is: the person's saved contacts and
//! their organisation's directory, and the people their mail app keeps from
//! their mail, counted only when they have mailed that address before (the
//! app's sent search, #210). Exactly one address for the name lets the write
//! through, and is recorded in the envelope; two, or none, leave it outside
//! (staged, as before). Every read is the person's own, authorised and
//! audited as any read the server makes for them (`authorised_read`).
//!
//! A pronoun is never resolved here; an address that only appears in what
//! a tool read, or in the model's words, is never one the person named.

use super::{Change, Destination, Envelope};
use crate::authorised_read::{Refused, SideRead, Within};
use crate::boundary::{Action, Facts};
use crate::config::Person;
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::state::Run;
use anyhow::Result;
use serde_json::{json, Value};

/// The reads that find a person by name, as the mail apps name them:
/// saved contacts (and Gmail's "Other contacts"), the organisation's
/// directory, and the people Outlook ranks from mail and meetings. Each is
/// called with `query` and answers a list of `{name, emails}` under
/// `contacts` or `people`.
pub const PEOPLE_READS: [&str; 3] = ["list_contacts", "list_directory", "list_people"];

/// The most names one write looks up, so one send costs a bounded number of reads.
const NAMES_LOOKED_UP_MAX: usize = 4;
/// The most words a name has.
const NAME_WORDS_MAX: usize = 4;
/// The longest name, in characters.
const NAME_MAX_CHARS: usize = 64;

/// Words that refer to someone without naming them: never looked up.
const NOT_NAMES: &[&str] = &[
    "i",
    "me",
    "my",
    "mine",
    "you",
    "your",
    "yours",
    "he",
    "him",
    "his",
    "she",
    "her",
    "hers",
    "it",
    "its",
    "we",
    "us",
    "our",
    "ours",
    "they",
    "them",
    "their",
    "theirs",
    "everyone",
    "everybody",
    "someone",
    "somebody",
    "anyone",
    "anybody",
    "all",
    "team",
    "the team",
    "them all",
    "myself",
    "yourself",
    "himself",
    "herself",
];

/// Whether `candidate` is shaped as a person's name: one to a few words
/// of letters (hyphens and apostrophes inside), never an address, a path
/// or a pronoun.
pub(crate) fn is_name(candidate: &str) -> bool {
    let c = candidate.trim();
    if c.is_empty() || c.chars().count() > NAME_MAX_CHARS || NOT_NAMES.contains(&c.to_lowercase().as_str()) {
        return false;
    }
    let words: Vec<&str> = c.split_whitespace().collect();
    let letters = |w: &&str| w.chars().all(|ch| ch.is_alphabetic() || matches!(ch, '-' | '\'' | '’')) && w.chars().any(char::is_alphabetic);
    words.len() <= NAME_WORDS_MAX && words.iter().all(letters) && words.iter().any(|w| w.chars().filter(|ch| ch.is_alphabetic()).count() >= 2)
}

/// Whether `name` stands in `text` as words of its own (case aside): "Jill"
/// does not stand in "Jillian".
fn stands_in(text: &str, name: &str) -> bool {
    let (hay, needle) = (text.to_lowercase(), name.to_lowercase());
    let word_char = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut from = 0;
    while let Some(i) = hay[from..].find(&needle) {
        let at = from + i;
        let end = at + needle.len();
        if !word_char(hay[..at].chars().next_back()) && !word_char(hay[end..].chars().next()) {
            return true;
        }
        from = at + needle.chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// The model's candidate as a name the person wrote: shaped as a name and
/// standing in their own words as written. None for anything else, so the
/// extraction model cannot add a name the person never wrote.
pub(crate) fn written_name(prompt: &str, candidate: &str) -> Option<String> {
    let name = candidate.trim().trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | '.' | ';' | ':' | '(' | ')'));
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    (is_name(&name) && stands_in(prompt, &name)).then_some(name)
}

/// One person a people read answered.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub name: Option<String>,
    pub emails: Vec<String>,
    /// Kept by the mail app from the person's mail (Gmail's "Other
    /// contacts", Outlook's ranked people), not saved by them or listed by
    /// their organisation: counted only once they have mailed the address.
    pub from_mail: bool,
}

/// The people a read answered, as `PEOPLE_READS` say them.
pub(crate) fn found_in(read: &str, answer: &Value) -> Vec<Found> {
    let mut out = vec![];
    for key in ["contacts", "people"] {
        for p in answer[key].as_array().into_iter().flatten() {
            let mut emails: Vec<String> = p["emails"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            emails.extend(p["email"].as_str().map(String::from));
            let from_mail = read == "list_people" || p["source"].as_str() == Some("other_contacts");
            out.push(Found { name: p["name"].as_str().map(String::from), emails, from_mail });
        }
    }
    out
}

/// Whether a person's display name holds every word of `written`.
fn name_matches(written: &str, display: &str) -> bool {
    let words =
        |s: &str| s.to_lowercase().split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '.' | '"')).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let have = words(display);
    let want = words(written);
    !want.is_empty() && want.iter().all(|w| have.contains(w))
}

/// The one address `written` names among `found`, and whether it is known
/// only from mail (so it counts once the person has mailed it). None when
/// no one, or more than one address, answers to the name.
pub(crate) fn pick(written: &str, found: &[Found]) -> Option<(Destination, bool)> {
    let mut picked: Option<(Destination, bool)> = None;
    for f in found.iter().filter(|f| f.name.as_deref().is_some_and(|n| name_matches(written, n))) {
        for d in f.emails.iter().filter_map(|e| Destination::parse_email(e)) {
            match &mut picked {
                None => picked = Some((d, f.from_mail)),
                Some((p, only_mail)) if *p == d => *only_mail &= f.from_mail,
                Some(_) => return None,
            }
        }
    }
    picked
}

impl Kernel {
    /// Whether every one of `targets` outside `env` is the one address a
    /// name the person wrote resolves to in their own data at `f`'s app.
    /// Each resolved address is recorded in the envelope, so a later write
    /// to it in the same scope reads nothing again.
    pub(crate) async fn named_cover(&self, a: &Action, f: &Facts, run: &Run, person: &Person, env: &Envelope, targets: &[Destination]) -> Result<bool> {
        let missing: Vec<&Destination> = targets.iter().filter(|t| !env.allows_destination(t)).collect();
        if missing.is_empty() || f.connector.is_none() || !missing.iter().all(|t| matches!(t, Destination::Email { .. })) {
            return Ok(false);
        }
        let names: Vec<&String> = env.user_named.iter().filter(|n| is_name(n)).take(NAMES_LOOKED_UP_MAX).collect();
        let mut resolved: Vec<Destination> = vec![];
        for (i, name) in names.into_iter().enumerate() {
            if missing.iter().all(|t| resolved.iter().any(|d| d.covers(t))) {
                break;
            }
            let Some(d) = self.resolve_name(a, f, run, person, name, i).await? else { continue };
            let change = Change::Resolved { scope_id: env.scope_id.clone(), name: name.clone(), destination: d.clone(), app: f.app.clone() };
            self.emit("kernel", Ev::Envelope(change)).await?;
            resolved.push(d);
        }
        Ok(missing.iter().all(|t| resolved.iter().any(|d| d.covers(t))))
    }

    /// The one address `name` resolves to through `f`'s app's people
    /// reads, as the person's own reads. Whatever stops a read counts as
    /// nothing found there; only a decision the log cannot keep is an error.
    async fn resolve_name(&self, a: &Action, f: &Facts, run: &Run, person: &Person, name: &str, i: usize) -> Result<Option<Destination>> {
        let mut found = vec![];
        for read in PEOPLE_READS {
            if crate::boundary::facts(self, &format!("{}__{read}", f.app)).is_none() {
                continue;
            }
            let prefix = format!("named{i}.{read}");
            let within = Within { run, action: a, prefix: &prefix, stage: "named", what: "name lookup" };
            match self.authorised_read(SideRead { person, app: &f.app, read, args: json!({ "query": name }), within: Some(within) }).await {
                Ok(answer) => found.extend(found_in(read, &answer)),
                Err(Refused::Audit(e)) => return Err(e),
                Err(r) => tracing::info!("{}'s {read} for a name {} wrote did not answer: {}", f.app, person.id, r.kind()),
            }
        }
        let Some((d, only_mail)) = pick(name, &found) else { return Ok(None) };
        if only_mail && !self.mailed_before(a, f, run, person, &d.display()).await? {
            return Ok(None);
        }
        Ok(Some(d))
    }
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
