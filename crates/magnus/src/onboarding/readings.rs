//! Discovery's readings (decisions/2026-11-29-onboarding-gathers-context.md):
//! what Magnus reads of a newcomer's apps, and when.
//!
//! Every app the person connected with a tool that reads is read, as any
//! run of theirs is offered it: no app needs an opt-in of its own first.
//! The first reading, the discovery, starts at the first sign-in or
//! connection that finds one connected, and reads them all. An app first
//! connected after it, while the person is still settling in
//! (`FOLLOW_UP_WINDOW_DAYS`), gets a reading of its own, once, unless a
//! reading already called its tools. One reading runs at a time: an app
//! connected while one runs is offered to it at its next call, and read on
//! its own after it when it was not. When each app was first connected is
//! the state's (`Ledger::first_connected`), so the choice never depends on
//! timing.

use super::{discovery_ids, is_discovery, is_mail_or_calendar};
use crate::config::Connector;
use crate::kernel::Kernel;
use crate::state::State;
use chrono::Utc;
use std::collections::BTreeSet;

/// How long after the person's first reading an app they connect gets a
/// reading of its own: the first week, while they set Magnus up.
pub const FOLLOW_UP_WINDOW_DAYS: i64 = 7;

/// What asks for a reading.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Trigger<'a> {
    /// A sign-in: only the first reading starts.
    SignIn,
    /// The person connected this app.
    Connected(&'a str),
    /// A reading ended: an app first connected after the discovery
    /// started, if one is still to read.
    Ended,
}

/// The task and run of the reading of `app` that follows the person's
/// discovery: once per app, and known as a discovery (`is_discovery`).
pub(crate) fn follow_up_ids(person: &str, app: &str) -> (String, String) {
    let (task, run) = discovery_ids(person);
    let tag = crate::chat::derived("app", app);
    let tag = tag.get(4..20).unwrap_or(&tag);
    (format!("{task}_{tag}"), format!("{run}_{tag}"))
}

/// Whether the connector has a tool that reads.
pub(crate) fn reads(c: &Connector) -> bool {
    c.tools.values().any(|t| t.risk == "read")
}

/// Whether one of the person's readings is running.
fn reading_now(s: &State, person: &str) -> bool {
    s.runs.values().any(|r| r.person == person && is_discovery(r) && !r.status.terminal())
}

impl Kernel {
    /// The person's apps that have a tool that reads, by name, with what
    /// they are called: their mail and calendar, and every other app they
    /// connected themselves. An app the organisation set up for everyone,
    /// which no one connects, is no reading of the person.
    pub(crate) fn work_apps(&self, person: &str) -> Vec<(String, String)> {
        self.all_connectors()
            .into_iter()
            .filter(|(c, _)| reads(c) && self.connected(c, person))
            .filter(|(c, _)| is_mail_or_calendar(&c.name) || self.read(|s| s.apps.connections(person, &c.name)).is_some())
            .map(|(c, _)| {
                let title = c.title.clone().unwrap_or_else(|| crate::connectors::title(&c.name));
                (c.name, title)
            })
            .collect()
    }

    /// Whether the person has an app connected that discovery can read.
    pub(crate) fn reads_work(&self, person: &str) -> bool {
        !self.work_apps(person).is_empty()
    }

    /// The apps whose tools a reading of the person's already called. The
    /// tools are gathered under the state lock and their apps looked up
    /// after it is let go: `boundary::facts` reads the state itself, and a
    /// read taken under another read deadlocks the server once a commit
    /// waits between them (std's lock queues new readers behind a waiting
    /// writer).
    fn read_already(&self, person: &str) -> BTreeSet<String> {
        let tools: BTreeSet<String> =
            self.read(|s| s.runs.values().filter(|r| r.person == person && is_discovery(r)).flat_map(|r| r.intents.values().map(|i| i.tool.clone())).collect());
        tools.iter().filter_map(|t| crate::boundary::facts(self, t)).map(|f| f.app).collect()
    }

    /// The app a follow-up reading is due for, if one is: the person's
    /// discovery started within the window, no reading of theirs runs, and
    /// the app (with a tool that reads) was first connected after the
    /// discovery started, has had no reading of its own, and no reading
    /// called its tools. Decided from the state alone, under the lock that
    /// starts readings, so whichever of a connection and a reading's end
    /// comes last starts it, and only once. The app just connected comes
    /// first.
    pub(crate) fn follow_up_due(&self, person: &str, trigger: Trigger<'_>) -> Option<(String, String)> {
        let preferred = match trigger {
            Trigger::SignIn => return None,
            Trigger::Connected(app) => Some(app),
            Trigger::Ended => None,
        };
        let mut apps = self.work_apps(person);
        apps.sort_by_key(|(app, _)| Some(app.as_str()) != preferred);
        let read = self.read_already(person);
        self.read(|s| {
            let first = s.tasks.get(&discovery_ids(person).0)?;
            if Utc::now() - first.created_at > chrono::Duration::days(FOLLOW_UP_WINDOW_DAYS) || reading_now(s, person) {
                return None;
            }
            apps.into_iter().find(|(app, _)| {
                s.onboarding.first_connected(person, app).is_some_and(|seq| seq > first.seq) && !s.tasks.contains_key(&follow_up_ids(person, app).0) && !read.contains(app.as_str())
            })
        })
    }
}
