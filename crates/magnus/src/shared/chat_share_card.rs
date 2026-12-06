//! Magnus finding people on the server by name, and putting a card in the
//! conversation that shares it with them (decisions/2026-12-06-share-a-chat-from-chat.md).
//! The card opens the chat's share review in the app (`chat_share`): the
//! person sees who it goes to, the documents that go with it and the answers
//! that used their private data, and nothing is shared until they confirm.
//! There is no second way to share a chat: a model call never shares one.

use crate::boundary::Action;
use crate::config::Person;
use crate::kernel::Kernel;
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

    /// `share_chat`: a card in this conversation that opens its share review
    /// with these people picked. Nothing is shared until the person confirms.
    pub(crate) fn share_chat_card(&self, a: &Action, key: &str) -> (String, bool, Option<Value>) {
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
