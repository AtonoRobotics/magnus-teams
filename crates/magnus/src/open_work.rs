//! Open work (decisions/2026-11-29-open-work-and-approved-plans.md): work
//! Magnus took on that is not finished when its run ends, kept by the
//! kernel until it is done, handed back or dropped.
//!
//! A run says where its work stands with `work_status` (`tool.rs`): done,
//! waiting (on a reply in a watched app, by a time, and what Magnus does
//! then), needs the person, or handed back. A run that changed something,
//! or that runs where an item is open, is asked once to say so before it
//! ends (`Kernel::open_work_nudge`). A waited-for reply, or the time, wakes
//! a review that names the item (`wake.rs`), or, for work that came from a
//! conversation, a turn in it (`turn.rs`). The person sees the open
//! items in the app and can drop one.
//!
//! The ledger keeps no words: what an item is for, what Magnus does then
//! and the sender it waits on are content of its `set` events, recalled
//! through the person's wall like a commitment's.

mod tool;
mod turn;
mod wake;

use crate::tools::Label;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) use tool::chat_answer;
pub use tool::router;
pub(crate) use turn::{turn_reply_shows, turn_thread};
pub(crate) use wake::{due_to_wake, is_reply, news, of_reason, reason, same_app};

/// Where a piece of work stands.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Magnus waits on the world: a reply, or a time.
    Waiting,
    /// Magnus waits on the person: a decision or something only they have.
    NeedsYou,
    Done,
    /// The person takes it from here.
    HandedBack,
}

impl Status {
    pub fn open(self) -> bool {
        matches!(self, Status::Waiting | Status::NeedsYou)
    }

    pub fn word(self) -> &'static str {
        match self {
            Status::Waiting => "waiting",
            Status::NeedsYou => "needs you",
            Status::Done => "done",
            Status::HandedBack => "handed back",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        match s {
            "waiting" => Some(Status::Waiting),
            "needs_you" => Some(Status::NeedsYou),
            "done" => Some(Status::Done),
            "handed_back" => Some(Status::HandedBack),
            _ => None,
        }
    }
}

/// What woke an item.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// A new message on the waited-for thread, or from the waited-for sender.
    Replied,
    /// Its time came first.
    Due,
}

impl Why {
    pub fn word(self) -> &'static str {
        match self {
            Why::Replied => "replied",
            Why::Due => "due",
        }
    }
}

/// One item's `set`: where it stands, with its words in full.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Set {
    pub id: String,
    pub person: String,
    /// The run that said so.
    pub run: String,
    #[serde(default)]
    pub task: Option<String>,
    /// The conversation the work came from, when it came from one.
    #[serde(default)]
    pub thread: Option<String>,
    pub status: Status,
    /// What the work is for, in a few words.
    #[serde(default)]
    pub what: String,
    /// What Magnus does when the time comes with no reply.
    #[serde(default)]
    pub then: String,
    /// The sender waited on: an address.
    #[serde(default)]
    pub waiting_from: String,
    /// The watched app the reply comes in.
    #[serde(default)]
    pub waiting_app: Option<String>,
    /// The app's thread (or conversation) id the reply comes on.
    #[serde(default)]
    pub waiting_thread: Option<String>,
    /// When to come back with no reply (`commitments::parse_by`).
    #[serde(default)]
    pub by: Option<String>,
    /// The taint of the run that said so: its words may come from mail.
    #[serde(default)]
    pub label: Label,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    /// An item recorded, or where it stands now. Each set carries the
    /// item's words in full as they stand.
    Set(Box<Set>),
    /// A review started for it.
    Woken { id: String, run: String, why: Why },
    /// A turn started for it in the conversation it came from (`turn.rs`).
    TurnStarted { id: String, person: String, run: String, why: Why },
    /// The person dropped it.
    Dropped { id: String, person: String },
}

impl Change {
    pub fn run(&self) -> Option<&str> {
        match self {
            Change::Set(set) => Some(&set.run),
            Change::Woken { run, .. } | Change::TurnStarted { run, .. } => Some(run),
            Change::Dropped { .. } => None,
        }
    }
}

/// One item as it stands.
#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub id: String,
    pub person: String,
    pub run: String,
    pub task: Option<String>,
    pub thread: Option<String>,
    pub status: Status,
    pub waiting_app: Option<String>,
    pub waiting_thread: Option<String>,
    pub by: Option<String>,
    /// Every set's taint, joined.
    pub label: Label,
    /// Its set events, whose content holds its words.
    pub seqs: Vec<i64>,
    pub at: DateTime<Utc>,
    pub changed: DateTime<Utc>,
    /// What woke it since it was last set, if anything did.
    pub woken: Vec<Why>,
    /// Every run woken for it.
    pub woken_runs: Vec<String>,
}

impl Item {
    /// Whether `run` is working on it: the run that set it, one in its
    /// conversation or task, or one woken for it.
    pub fn concerns(&self, run: &str, task: &str, thread: Option<&str>) -> bool {
        self.run == run || self.task.as_deref() == Some(task) || (thread.is_some() && self.thread.as_deref() == thread) || self.woken_runs.iter().any(|r| r == run)
    }
}

/// A turn started in an item's conversation: the item, its person, when,
/// and where the turn left the item, once it said.
#[derive(Clone, Debug)]
pub struct Turn {
    pub item: String,
    pub person: String,
    pub at: DateTime<Utc>,
    pub left: Option<Status>,
}

/// Every person's items, open or closed. A dropped one leaves; the turns
/// woken for it stay, so a turn's text still reads as the server's.
#[derive(Default, Clone, Debug)]
pub struct Ledger {
    items: BTreeMap<String, Item>,
    /// Turns by their run.
    turns: BTreeMap<String, Turn>,
}

/// Their items, which say what they are working on.
impl crate::forget::Forget for Ledger {
    fn forget(&mut self, who: &crate::forget::Erased) {
        self.items.retain(|_, i| !who.is(&i.person));
        self.turns.retain(|_, t| !who.is(&t.person));
    }
}

impl Ledger {
    pub fn apply(&mut self, seq: i64, at: DateTime<Utc>, c: &Change) {
        match c {
            Change::Set(set) => {
                let Set { id, person, run, task, thread, status, waiting_app, waiting_thread, by, label, .. } = &**set;
                if let Some(t) = self.turns.get_mut(run).filter(|t| &t.item == id && &t.person == person) {
                    t.left = Some(*status);
                }
                let i = self.items.entry(id.clone()).or_insert_with(|| Item {
                    id: id.clone(),
                    person: person.clone(),
                    run: run.clone(),
                    task: task.clone(),
                    thread: thread.clone(),
                    status: *status,
                    waiting_app: None,
                    waiting_thread: None,
                    by: None,
                    label: Label::default(),
                    seqs: vec![],
                    at,
                    changed: at,
                    woken: vec![],
                    woken_runs: vec![],
                });
                if &i.person != person {
                    return;
                }
                i.run = run.clone();
                i.task = i.task.take().or_else(|| task.clone());
                i.thread = i.thread.take().or_else(|| thread.clone());
                i.status = *status;
                i.waiting_app = waiting_app.clone();
                i.waiting_thread = waiting_thread.clone();
                i.by = by.clone();
                i.label = i.label.join(*label);
                i.seqs.push(seq);
                i.changed = at;
                i.woken.clear();
            }
            Change::Woken { id, run, why } => {
                if let Some(i) = self.items.get_mut(id) {
                    i.woken.push(*why);
                    i.woken_runs.push(run.clone());
                }
            }
            Change::TurnStarted { id, person, run, why } => {
                let Some(i) = self.items.get_mut(id).filter(|i| &i.person == person) else { return };
                i.woken.push(*why);
                i.woken_runs.push(run.clone());
                self.turns.insert(run.clone(), Turn { item: id.clone(), person: person.clone(), at, left: None });
            }
            Change::Dropped { id, person } => {
                if self.items.get(id).is_some_and(|i| &i.person == person) {
                    self.items.remove(id);
                }
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Item> {
        self.items.get(id)
    }

    /// The person's open items, oldest first.
    pub fn open_of<'a>(&'a self, person: &'a str) -> impl Iterator<Item = &'a Item> + 'a {
        let mut v: Vec<&Item> = self.items.values().filter(|i| i.person == person && i.status.open()).collect();
        v.sort_by_key(|i| i.at);
        v.into_iter()
    }

    /// The turn `run` is, when it is one started for an item.
    pub fn turn(&self, run: &str) -> Option<&Turn> {
        self.turns.get(run)
    }

    /// When the person's turns for items started, which their wake budget counts.
    pub fn turn_starts<'a>(&'a self, person: &'a str) -> impl Iterator<Item = &'a DateTime<Utc>> + 'a {
        self.turns.values().filter(move |t| t.person == person).map(|t| &t.at)
    }

    /// The person's items, open and closed.
    pub fn of<'a>(&'a self, person: &'a str) -> impl Iterator<Item = &'a Item> + 'a {
        self.items.values().filter(move |i| i.person == person)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(id: &str, person: &str, run: &str, status: Status) -> Change {
        Change::Set(Box::new(Set {
            id: id.into(),
            person: person.into(),
            run: run.into(),
            task: Some(format!("t-{run}")),
            thread: Some("th1".into()),
            status,
            what: "follow up".into(),
            then: String::new(),
            waiting_from: String::new(),
            waiting_app: Some("gmail".into()),
            waiting_thread: Some("abc".into()),
            by: Some("2026-12-04".into()),
            label: Label { untrusted: true, private: true },
        }))
    }

    #[test]
    fn an_item_stays_open_until_it_is_done_and_a_set_rearms_its_wakes() {
        let mut l = Ledger::default();
        l.apply(1, Utc::now(), &set("work_1", "sam", "r1", Status::Waiting));
        assert_eq!(l.open_of("sam").count(), 1);
        l.apply(2, Utc::now(), &Change::Woken { id: "work_1".into(), run: "r2".into(), why: Why::Replied });
        let i = l.get("work_1").unwrap();
        assert_eq!(i.woken, vec![Why::Replied]);
        assert!(i.concerns("r2", "t-other", None), "the run woken for it works on it");
        l.apply(3, Utc::now(), &set("work_1", "sam", "r2", Status::Waiting));
        assert!(l.get("work_1").unwrap().woken.is_empty(), "a new set waits afresh");
        assert_eq!(l.get("work_1").unwrap().seqs, vec![1, 3]);
        l.apply(4, Utc::now(), &set("work_1", "sam", "r2", Status::Done));
        assert_eq!(l.open_of("sam").count(), 0);
        assert_eq!(l.of("sam").count(), 1);
    }

    /// A turn woken for an item is known by its run, keeps where it left
    /// the item, counts for its person's wake budget, and stays known once
    /// the item is dropped, so its text still reads as the server's.
    #[test]
    fn a_turn_for_an_item_keeps_where_it_left_it() {
        let mut l = Ledger::default();
        l.apply(1, Utc::now(), &set("work_1", "sam", "r1", Status::Waiting));
        l.apply(2, Utc::now(), &Change::TurnStarted { id: "work_1".into(), person: "bob".into(), run: "r_bob".into(), why: Why::Replied });
        assert!(l.turn("r_bob").is_none(), "someone else's turn for sam's item");
        l.apply(3, Utc::now(), &Change::TurnStarted { id: "work_1".into(), person: "sam".into(), run: "r2".into(), why: Why::Replied });
        assert_eq!(l.get("work_1").unwrap().woken_runs, vec!["r2".to_string()]);
        assert_eq!(l.turn("r2").map(|t| (t.item.as_str(), t.left)), Some(("work_1", None)));
        l.apply(4, Utc::now(), &set("work_1", "sam", "r2", Status::Done));
        assert_eq!(l.turn("r2").and_then(|t| t.left), Some(Status::Done));
        assert_eq!(l.turn_starts("sam").count(), 1);
        assert_eq!(l.turn_starts("bob").count(), 0);
        l.apply(5, Utc::now(), &Change::Dropped { id: "work_1".into(), person: "sam".into() });
        assert!(l.turn("r2").is_some());
    }

    #[test]
    fn only_its_person_changes_or_drops_an_item() {
        let mut l = Ledger::default();
        l.apply(1, Utc::now(), &set("work_1", "sam", "r1", Status::Waiting));
        l.apply(2, Utc::now(), &set("work_1", "bob", "r9", Status::Done));
        assert_eq!(l.get("work_1").unwrap().status, Status::Waiting);
        l.apply(3, Utc::now(), &Change::Dropped { id: "work_1".into(), person: "bob".into() });
        assert!(l.get("work_1").is_some());
        l.apply(4, Utc::now(), &Change::Dropped { id: "work_1".into(), person: "sam".into() });
        assert!(l.get("work_1").is_none());
        assert_eq!(l.open_of("bob").count(), 0);
    }
}
