//! Magnus finding people on the server by name, and sharing the conversation
//! with them (decisions/2026-12-06-share-a-chat-from-chat.md,
//! decisions/2026-12-10-asked-in-chat-is-done.md). When the person's own
//! words in the conversation name everyone it goes to, it is shared as their
//! asking said, when the turn ends, as the review's Share does
//! (`chat_share::share_as`). Otherwise a card opens the chat's share review
//! in the app and nothing is shared until the person confirms there.

use crate::boundary::Action;
use crate::config::Person;
use crate::kernel::Kernel;
use crate::state::Run;
use axum::response::IntoResponse;
use serde_json::{json, Value};

/// The most people `find_people` lists at once.
const MAX_FOUND: usize = 50;

/// People on the server whose name or id matches `wanted`, ignoring case:
/// the whole name or id, else the first name, else any part of the name.
pub(crate) fn matching<'a>(people: &'a [Person], wanted: &str) -> Vec<&'a Person> {
    let w = wanted.trim().to_lowercase();
    if w.is_empty() {
        return vec![];
    }
    let name = |p: &Person| p.name.to_lowercase();
    let tiers: [&dyn Fn(&Person) -> bool; 3] =
        [&|p| name(p) == w || p.id.to_lowercase() == w, &|p| name(p).split_whitespace().next() == Some(w.as_str()), &|p| name(p).contains(&w)];
    tiers.iter().map(|t| people.iter().filter(|p| t(p)).collect::<Vec<_>>()).find(|v| !v.is_empty()).unwrap_or_default()
}

/// Whether `wanted` is in the person's own words, as a whole word or words,
/// ignoring case: they named this person themselves.
pub(crate) fn named_in(words: &str, wanted: &str) -> bool {
    let w = wanted.trim().to_lowercase();
    let words = words.to_lowercase();
    !w.is_empty()
        && words.match_indices(&w).any(|(at, _)| {
            let before = words[..at].chars().next_back();
            let after = words[at + w.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

fn listed(p: &Person) -> Value {
    json!({ "id": p.id, "name": p.name })
}

impl Kernel {
    /// `find_people`: who is on this server, by name, the asker aside.
    pub(crate) fn find_people(&self, a: &Action) -> (String, bool, Option<Value>) {
        let me = self.read(|s| s.runs.get(&a.run).map(|r| r.person.clone())).unwrap_or_default();
        let others: Vec<Person> = self.people().all().into_iter().filter(|p| p.id != me).collect();
        let name = a.input["name"].as_str().map(str::trim).unwrap_or_default();
        let found: Vec<&Person> = if name.is_empty() { others.iter().collect() } else { matching(&others, name) };
        if found.is_empty() {
            return (format!("No one else on this server is named {name:?}."), false, Some(json!({ "people": [] })));
        }
        let lines: Vec<String> = found.iter().take(MAX_FOUND).map(|p| format!("{} (id {})", p.name, p.id)).collect();
        let more = found.len().saturating_sub(MAX_FOUND);
        let tail = if more > 0 { format!("\n…and {more} more: give a name to narrow it.") } else { String::new() };
        (format!("{}{tail}", lines.join("\n")), false, Some(json!({ "people": found.iter().take(MAX_FOUND).map(|p| listed(p)).collect::<Vec<_>>() })))
    }

    /// `share_chat`: shared with these people when the turn ends, if the
    /// person's own words named each of them; otherwise a card in this
    /// conversation that opens its share review with them picked.
    pub(crate) async fn share_chat_tool(&self, a: &Action, key: &str) -> (String, bool, Option<Value>) {
        let card = self.share_chat_card(a, key);
        let Some(mut data) = card.2.clone() else { return card };
        let Some(run) = self.read(|s| s.runs.get(&a.run).cloned()) else { return card };
        let theirs = Box::pin(self.run_words(&run)).await.map(|w| w.said(&[crate::run_words::Source::Person]).join("\n")).unwrap_or_default();
        let asked = a.input["people"].as_array().into_iter().flatten().filter_map(Value::as_str).all(|n| named_in(&theirs, n));
        if !asked {
            return card;
        }
        data["at_end"] = json!(true);
        let names: Vec<&str> = data["people"].as_array().into_iter().flatten().filter_map(|p| p["name"].as_str()).collect();
        let text = format!("This conversation is shared with {} when this turn ends, with the documents made in it, as the person asked.", names.join(", "));
        (text, false, Some(data))
    }

    /// The shares a chat turn was asked for, made as its turn ends. One the
    /// server refuses (an app a reader may not use) stays a card for the
    /// person, which says why when they open it.
    pub(crate) async fn share_at_end(&self, run: &Run) {
        let Some(p) = self.person(&run.person) else { return };
        let asked: Vec<Value> =
            run.intents.values().filter(|i| i.tool == "share_chat").filter_map(|i| i.result.as_ref()?.data.clone()).filter(|d| d["at_end"] == json!(true)).collect();
        for d in asked {
            let thread = d["share"].as_str().unwrap_or_default().to_string();
            let people = d["people"].as_array().into_iter().flatten().filter_map(|x| x["id"].as_str().map(String::from)).collect();
            let b = super::chat_share::Share { people, ..Default::default() };
            let shared = Box::pin(super::chat_share::share_as(self, &p, thread, b)).await.map(|r| r.status());
            if !shared.as_ref().is_ok_and(|s| s.is_success()) {
                tracing::warn!("sharing {}'s chat at the end of {} was refused: {:?}", p.id, run.id, shared.map_err(|e| e.into_response().status()));
            }
        }
    }

    /// The card: it opens the share review with these people picked.
    fn share_chat_card(&self, a: &Action, key: &str) -> (String, bool, Option<Value>) {
        let no = |why: String| (format!("No card was put up: {why}"), true, None);
        let Some((person, thread, in_shared)) = self.read(|s| {
            let r = s.runs.get(&a.run)?;
            let thread = s.authority(&a.run)?.chat.as_ref().map(|c| c.thread.clone());
            Some((r.person.clone(), thread, s.shared.run_of(&r.task).is_some()))
        }) else {
            return no("this run is not known.".into());
        };
        let Some(me) = self.person(&person) else { return no("the person is not known.".into()) };
        if in_shared {
            return no("this conversation is a shared one already; its members add people from its member list.".into());
        }
        let Some(thread) = thread else { return no("only a conversation can be shared, and this run is not one.".into()) };
        if crate::people::rights(&me).held_to_guest_limits() {
            return no("a guest cannot share a conversation.".into());
        }
        if let Some((ws, _)) = self.read(|s| s.shared.shared_chat(&person, &thread)) {
            let name = self.read(|s| s.shared.workspace(&ws).map(|w| w.name.clone())).unwrap_or_default();
            return (format!("This conversation is shared already, as {name:?}."), false, None);
        }
        let others: Vec<Person> = self.people().all().into_iter().filter(|p| p.id != person).collect();
        let mut picked: Vec<&Person> = vec![];
        for wanted in a.input["people"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            match matching(&others, wanted).as_slice() {
                [one] => picked.push(one),
                [] => return no(format!("no one else on this server is named {wanted:?}; find_people lists who is.")),
                many => return no(format!("{wanted:?} could be {}: give their full name or id.", many.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "))),
            }
        }
        picked.sort_by(|x, y| x.id.cmp(&y.id));
        picked.dedup_by(|x, y| x.id == y.id);
        if picked.is_empty() {
            return no("people names no one.".into());
        }
        let names: Vec<&str> = picked.iter().map(|p| p.name.as_str()).collect();
        let data = json!({ "card": crate::chat::derived("card", key), "share": thread, "people": picked.iter().map(|p| listed(p)).collect::<Vec<_>>() });
        (
            format!(
                "A card to share this conversation with {} is in front of the person. It is shared when they confirm it in its review, where they also see the documents that go with it and choose whether answers that used their private data go too.",
                names.join(", ")
            ),
            false,
            Some(data),
        )
    }

    /// A share card as the person sees it now: open, or the chat shared and
    /// where it went.
    pub(crate) fn share_card(&self, person: &str, d: &Value) -> Value {
        let mut e = d.clone();
        let thread = d["share"].as_str().unwrap_or_default();
        match self.read(|s| s.shared.shared_chat(person, thread)) {
            Some((ws, channel)) => {
                e["state"] = json!("shared");
                e["workspace"] = json!(ws);
                e["channel"] = json!(channel);
            }
            None => e["state"] = json!("open"),
        }
        e
    }
}
