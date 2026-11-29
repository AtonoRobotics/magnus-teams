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
//! its own after it when it was not.

use super::{discovery_ids, is_discovery, is_mail_or_calendar};
use crate::config::Connector;
use crate::kernel::Kernel;
use crate::state::State;
use chrono::{DateTime, Utc};
use std::collections::BTreeSet;

/// How long after the person's first reading an app they connect gets a
/// reading of its own: the first week, while they set Magnus up.
pub const FOLLOW_UP_WINDOW_DAYS: i64 = 7;

/// The most recent connections, across the organisation, a reading's end
/// looks through for the apps connected while it ran: far more than a
/// company of fifty connects in the minutes a reading takes.
const MAX_CONNECTIONS_LOOKED_AT: i64 = 500;

/// What asks for a reading.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Trigger<'a> {
    /// A sign-in: only the first reading starts.
    SignIn,
    /// The person connected this app.
    Connected(&'a str),
    /// A reading that started then ended: an app first connected while it
    /// ran, if one is still to read.
    Ended(DateTime<Utc>),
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

    /// Whether a reading of the person's already called a tool of `app`.
    fn read_already(&self, s: &State, person: &str, app: &str) -> bool {
        s.runs
            .values()
            .filter(|r| r.person == person && is_discovery(r))
            .flat_map(|r| r.intents.values())
            .any(|i| crate::boundary::facts(self, &i.tool).is_some_and(|f| f.app == app))
    }

    /// The app a follow-up reading is due for, if one is: the person's
    /// discovery started within the window, no reading of theirs runs, and
    /// the app (connected for the first time since, with a tool that reads)
    /// has had no reading of its own and no reading called its tools.
    pub(crate) async fn follow_up_due(&self, person: &str, trigger: Trigger<'_>) -> anyhow::Result<Option<(String, String)>> {
        let new: BTreeSet<String> = match trigger {
            Trigger::SignIn => return Ok(None),
            Trigger::Connected(app) if self.read(|s| s.apps.connections(person, app)) == Some(1) => BTreeSet::from([app.to_string()]),
            Trigger::Connected(_) => return Ok(None),
            Trigger::Ended(since) => {
                let recent = self.log.of_kinds(&["app_connected"], MAX_CONNECTIONS_LOOKED_AT).await?;
                recent.into_iter().filter(|(_, at, _, b)| *at > since && b["person"] == person).filter_map(|(_, _, _, b)| b["app"].as_str().map(String::from)).collect()
            }
        };
        let candidates: Vec<(String, String)> = self.work_apps(person).into_iter().filter(|(n, _)| new.contains(n)).collect();
        Ok(self.read(|s| {
            let first = s.tasks.get(&discovery_ids(person).0)?;
            if Utc::now() - first.created_at > chrono::Duration::days(FOLLOW_UP_WINDOW_DAYS) || reading_now(s, person) {
                return None;
            }
            candidates.into_iter().find(|(app, _)| !s.tasks.contains_key(&follow_up_ids(person, app).0) && !self.read_already(s, person, app))
        }))
    }
}
