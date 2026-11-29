//! Open work (decisions/2026-11-29-open-work-and-approved-plans.md): work
//! Magnus took on that is not finished when its run ends, kept by the
//! kernel until it is done, handed back or dropped.
//!
//! A run says where its work stands with `work_status` (`tool.rs`): done,
//! waiting (on a reply in a watched app, by a time, and what Magnus does
//! then), needs the person, or handed back. A run that changed something,
//! or that runs where an item is open, is asked once to say so before it
//! ends (`Kernel::open_work_nudge`). A waited-for reply, or the time, wakes
//! a review that names the item (`wake.rs`). The person sees the open
//! items in the app and can drop one.
//!
//! The ledger keeps no words: what an item is for, what Magnus does then
//! and the sender it waits on are content of its `set` events, recalled
//! through the person's wall like a commitment's.

mod tool;
mod wake;

use crate::tools::Label;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub use tool::router;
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
    /// The person dropped it.
    Dropped { id: String, person: String },
}

impl Change {
    pub fn run(&self) -> Option<&str> {
        match self {
            Change::Set(set) => Some(&set.run),
            Change::Woken { run, .. } => Some(run),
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

/// Every person's items, open or closed. A dropped one leaves.
#[derive(Default, Clone, Debug)]
pub struct Ledger {
    items: BTreeMap<String, Item>,
}

/// Their items, which say what they are working on.
impl crate::forget::Forget for Ledger {
    fn forget(&mut self, who: &crate::forget::Erased) {
        self.items.retain(|_, i| !who.is(&i.person));
    }
}

impl Ledger {
    pub fn apply(&mut self, seq: i64, at: DateTime<Utc>, c: &Change) {
        match c {
            Change::Set(set) => {
                let Set { id, person, run, task, thread, status, waiting_app, waiting_thread, by, label, .. } = &**set;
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
