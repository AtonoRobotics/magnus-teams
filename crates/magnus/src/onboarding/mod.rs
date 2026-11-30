//! "Magnus learns about you" (decisions/2026-11-28-onboarding-in-magnus.md,
//! decisions/2026-11-28-learn-about-you.md, 2026-11-28-when-the-welcome-opens.md,
//! 2026-11-29-onboarding-gathers-context.md): Magnus opens the person's main
//! conversation with its welcome, reads their apps and proposes what it
//! noticed about them, and, for an owner or admin, about the company.
//!
//! - **The welcome** (`welcome.rs`) opens once ever, at the first of: a
//!   sign-in at the cold start with a mail or calendar app connected; the
//!   first connection of one at the cold start; the onboarding's Finish
//!   setup (`POST /v1/onboarding/start`). It is one chat turn of Magnus's own
//!   in a conversation marked as the welcome (`Ev::WelcomeOpened`), titled
//!   "Main thread". Its `suggest` calls are `suggestion` items, one each,
//!   shown both as cards in that conversation and in Explore's For you: one
//!   item, one state.
//! - **Discovery** starts at the first moment a newcomer (or someone with a
//!   welcome) has an app connected that it can read, any app with a tool
//!   that reads: on the onboarding's first screen, so its proposals arrive
//!   while they go through the next ones. An app connected in their first
//!   week is read too (`readings.rs`). Each reading is a run of Magnus's
//!   own, as a review is, one at a time, that may call `notice_fact`
//!   (`noticed.rs`) and `notice_schedule` (`schedule.rs`).
//!   When it ends having proposed something, the person gets one notice,
//!   "Here's what I know about you".
//! - **A noticed fact is not memory** until the person keeps it: it is its
//!   own kind (`Ev::FactNoticed`, `Ev::ScheduleNoticed`), never in a run's
//!   context nor in `memory_search`. Keep writes where typing the answer
//!   would: a memory fact as the person's own, their preferences, or the
//!   company's context (`company.rs`); Wrong keeps it from being proposed
//!   again from the same sources.
//! - **About you** (`about.rs`) and **Your company** (`company.rs`) are the
//!   onboarding's own reads and writes of those stores.

mod about;
mod company;
pub mod edits_teach;
mod noticed;
mod readings;
mod routes;
mod schedule;
mod sources;
mod welcome;
mod wire;

pub use about::AboutYou;
pub use company::{Company, SalesVisibility, COMPANY_PATH};
pub(crate) use readings::Trigger;
pub use routes::router;
pub use sources::PROFILE_TOOLS;
pub use wire::{Discovery, NoticedFact, NoticedList, NoticedSourceWire, OnboardingState};

use crate::events::{Ev, NoticedSource};
use crate::log::Event;
use crate::state::{Run, State};
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;

/// The tool discovery proposes a fact with.
pub const NOTICE_TOOL: &str = "notice_fact";
/// The tool discovery proposes working hours, time zone and scheduling with.
pub const SCHEDULE_TOOL: &str = "notice_schedule";
/// What a noticed fact may be about: the person, then (`company_`, for an
/// owner or admin alone) the company, one kind for each field of its context.
pub const KINDS: [&str; 16] = [
    "role",
    "responsibility",
    "priority",
    "contact",
    "working_pattern",
    "preference",
    "style",
    "other",
    "company_name",
    "company_does",
    "company_website",
    "company_customers",
    "company_suppliers",
    "company_who",
    "company_projects",
    "company_sales",
];
/// The kind of a noticed role: one fact, so keeping one replaces the last.
pub const ROLE: &str = "role";
/// The kind a schedule proposal is listed under.
pub const SCHEDULE: &str = "schedule";

/// Whether a kind is about the company, not the person.
pub fn is_company(kind: &str) -> bool {
    kind.starts_with("company_")
}
/// A fact Magnus infers needs this many sources (proposal M3: "Patterns
/// need more than one source").
pub const MIN_NOTICED_SOURCES: usize = 2;
/// The most sources one noticed fact names.
pub const MAX_NOTICED_SOURCES: usize = 6;
/// The shortest quote taken, as for commitments: shorter words are found
/// almost anywhere.
pub const MIN_NOTICED_QUOTE_CHARS: usize = crate::commitments::MIN_QUOTE;
/// The longest quote a source keeps.
pub const MAX_NOTICED_QUOTE_CHARS: usize = 300;
/// The most proposals one discovery run makes. Twelve covered the six
/// kinds about the person; discovery now also reads profiles, contacts,
/// documents and work apps, proposes a schedule, and for an admin the
/// company's six fields, so twice that.
pub const MAX_NOTICED_PER_RUN: usize = 24;
/// The longest name a source is shown under.
pub const MAX_SOURCE_LABEL_CHARS: usize = 120;
/// A notice's reason when discovery has proposed what it noticed.
pub const DISCOVERY: &str = "discovery";
/// Where that notice leads in the app.
pub const YOU_PAGE: &str = "#/you";
/// What that notice says.
pub const DISCOVERY_NOTICE: &str = "Here's what I know about you";
/// How the welcome message ends, while Magnus reads on.
pub const STILL_READING: &str = "I'm still reading your apps. I'll tell you when your page is ready.";
/// What the welcome conversation is called.
pub const MAIN_THREAD: &str = "Main thread";
/// The apps (catalog ids) whose connection at the cold start opens the
/// welcome: mail and calendar, where most of a person's work shows. Any
/// app with a tool that reads starts discovery (`readings.rs`).
pub const MAIL_AND_CALENDAR: [&str; 4] = ["google-gmail", "microsoft-outlook", "google-calendar", "microsoft-calendar"];

/// Whether `app` is a mail or calendar app, whose connection opens the welcome.
pub fn is_mail_or_calendar(app: &str) -> bool {
    MAIL_AND_CALENDAR.contains(&app)
}

/// The welcome conversation Magnus opened for a person.
#[derive(Clone, Debug)]
pub struct Welcome {
    pub thread: String,
    pub task: String,
    pub at: DateTime<Utc>,
    /// Whether an app discovery reads was connected when it opened: its
    /// message then says Magnus reads on.
    pub reads: bool,
}

/// The person's answer to a noticed fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Kept, as this memory fact.
    Kept(String),
    Wrong,
}

/// A fact Magnus noticed about a person, with their answer.
#[derive(Clone, Debug)]
pub struct Noticed {
    pub id: String,
    pub person: String,
    pub run: String,
    pub kind: String,
    pub statement: String,
    pub sources: Vec<NoticedSource>,
    pub at: DateTime<Utc>,
    pub answer: Option<Answer>,
    /// A schedule's typed preference values (`scheduling::Proposed`).
    pub prefs: Option<serde_json::Value>,
}

impl Noticed {
    /// The mail and events it rests on.
    pub fn handles(&self) -> std::collections::BTreeSet<&str> {
        self.sources.iter().map(|s| s.handle.as_str()).collect()
    }
}

/// The welcomes and the noticed facts, folded from the log.
#[derive(Default, Debug)]
pub struct Ledger {
    welcomes: BTreeMap<String, Welcome>,
    noticed: BTreeMap<String, Noticed>,
    /// The seq of each person's first connection of each app, by person
    /// and app: an app first connected after their discovery started gets
    /// a reading of its own (`readings.rs`).
    first_connected: BTreeMap<(String, String), i64>,
}

impl Ledger {
    pub fn apply(&mut self, e: &Event) {
        match &e.ev {
            Ev::AppConnected { app, person, .. } => {
                self.first_connected.entry((person.clone(), app.clone())).or_insert(e.seq);
            }
            // Opened once: a second record changes nothing.
            Ev::WelcomeOpened(p) => {
                self.welcomes.entry(p.person.clone()).or_insert(Welcome { thread: p.thread.clone(), task: p.task.clone(), at: e.at, reads: p.reads });
            }
            Ev::FactNoticed(p) => {
                let n = Noticed {
                    id: p.id.clone(),
                    person: p.person.clone(),
                    run: p.run.clone(),
                    kind: p.fact_kind.clone(),
                    statement: p.statement.clone(),
                    sources: p.sources.clone(),
                    at: e.at,
                    answer: None,
                    prefs: None,
                };
                self.noticed.entry(p.id.clone()).or_insert(n);
            }
            Ev::ScheduleNoticed(p) => {
                let n = Noticed {
                    id: p.id.clone(),
                    person: p.person.clone(),
                    run: p.run.clone(),
                    kind: SCHEDULE.into(),
                    statement: p.statement.clone(),
                    sources: p.sources.clone(),
                    at: e.at,
                    answer: None,
                    prefs: Some(p.prefs.clone()),
                };
                self.noticed.entry(p.id.clone()).or_insert(n);
            }
            Ev::NoticedKept(p) => self.answer(&p.id, &p.person, Answer::Kept(p.memory.clone())),
            Ev::NoticedWrong(p) => self.answer(&p.id, &p.person, Answer::Wrong),
            _ => {}
        }
    }

    /// The first answer counts, and only the person's own.
    fn answer(&mut self, id: &str, person: &str, a: Answer) {
        if let Some(n) = self.noticed.get_mut(id).filter(|n| n.person == person && n.answer.is_none()) {
            n.answer = Some(a);
        }
    }

    /// The seq of the person's first connection of `app`, if they connected it.
    pub fn first_connected(&self, person: &str, app: &str) -> Option<i64> {
        self.first_connected.get(&(person.to_string(), app.to_string())).copied()
    }

    pub fn welcome(&self, person: &str) -> Option<&Welcome> {
        self.welcomes.get(person)
    }

    pub fn noticed(&self, id: &str) -> Option<&Noticed> {
        self.noticed.get(id)
    }

    /// A person's noticed facts, answered or not, oldest first.
    pub fn noticed_of<'a>(&'a self, person: &'a str) -> impl Iterator<Item = &'a Noticed> + 'a {
        let mut v: Vec<&Noticed> = self.noticed.values().filter(|n| n.person == person).collect();
        v.sort_by_key(|n| n.at);
        v.into_iter()
    }
}

/// Their welcome and what Magnus noticed about them go, with the words:
/// the log's copy is deleted with the rest of their content.
impl crate::forget::Forget for Ledger {
    fn forget(&mut self, who: &crate::forget::Erased) {
        self.welcomes.retain(|p, _| !who.is(p));
        self.noticed.retain(|_, n| !who.is(&n.person));
        self.first_connected.retain(|(p, _), _| !who.is(p));
    }
}

/// The key a person's cold start is started once under: the one the
/// cold-start opener has always used, so no one who had one gets another.
pub(crate) fn cold_start_key(person: &str) -> String {
    format!("opener:{person}")
}

/// Whether the person has nothing here yet: no conversation, task or
/// branch of theirs, Magnus's own background work (an app's opener, a
/// review) aside. Only then does a sign-in or a connection open the
/// welcome, so no one already at work here is welcomed.
pub(crate) fn is_cold(s: &State, person: &str) -> bool {
    use crate::run::kind::RunKind;
    let theirs = s.tasks.values().any(|t| t.person == person && RunKind::of(s, &t.run_id) != RunKind::Review);
    !theirs && !s.thread_extras.branches().values().any(|b| b.person == person)
}

/// Whether `t` is its person's welcome.
pub fn is_welcome_task(s: &State, t: &crate::state::Task) -> bool {
    s.onboarding.welcome(&t.person).is_some_and(|w| w.task == t.task_id)
}

/// The task and run of a person's discovery, their first reading, once
/// ever. An app's own reading after it is `readings::follow_up_ids`.
pub(crate) fn discovery_ids(person: &str) -> (String, String) {
    let key = format!("discovery:{person}");
    (crate::chat::derived("task", &key), crate::chat::derived("run", &key))
}

/// Whether `run` is one of its person's readings, their discovery or an
/// app's after it: not a sub-agent of one.
pub fn is_discovery(run: &Run) -> bool {
    let (first, _) = discovery_ids(&run.person);
    run.task == first || run.task.strip_prefix(&first).is_some_and(|rest| rest.starts_with('_'))
}

/// Whether `run` is its person's welcome turn.
pub fn is_welcome_turn(s: &State, run: &str) -> bool {
    s.runs.get(run).is_some_and(|r| s.onboarding.welcome(&r.person).is_some_and(|w| w.task == r.task))
}

/// Why `run` may not use `tool`, if it may not: `notice_fact` and
/// `notice_schedule` are for the person's discovery alone.
pub(crate) fn placement(run: &Run, tool: &str) -> Option<String> {
    ((tool == NOTICE_TOOL || tool == SCHEDULE_TOOL) && !is_discovery(run))
        .then(|| format!("{tool} is only for Magnus's first reading of the person's apps, as they start using Magnus."))
}

impl crate::kernel::Kernel {
    /// Whether `person` is an owner or admin here: the one who keeps the
    /// company's context for everyone.
    pub(crate) async fn administers(&self, person: &str) -> bool {
        match self.person(person) {
            Some(p) => self.authority(&p).await.administers(),
            None => false,
        }
    }
}

/// Where the person's discovery stands: running from the welcome (with an
/// app it reads connected, `reads`) while any reading of theirs runs, done
/// after, none while there is no welcome or nothing for it to read.
pub fn discovery(s: &State, person: &str, reads: bool) -> Discovery {
    let (task, _) = discovery_ids(person);
    if s.tasks.contains_key(&task) {
        let running = s.runs.values().any(|r| r.person == person && is_discovery(r) && !r.status.terminal());
        return if running { Discovery::Running } else { Discovery::Done };
    }
    match s.onboarding.welcome(person) {
        Some(_) if reads => Discovery::Running,
        _ => Discovery::None,
    }
}

/// The welcome conversation as the person may still open it: none once in
/// the trash or removed.
pub fn welcome_thread(s: &State, person: &str) -> Option<String> {
    s.onboarding.welcome(person).map(|w| w.thread.clone()).filter(|t| !s.trash.gone(t))
}

#[cfg(test)]
mod noticed_tests;

#[cfg(test)]
mod welcome_tests;

#[cfg(test)]
mod context_tests;

#[cfg(test)]
mod readings_tests;
