//! Openers (behavior spec, Suggestions and proposals: "at cold start, and
//! for each newly connected app, Magnus looks at what it may see and
//! proposes two or three things it could take over"; behavior.md step 4,
//! #255). Magnus starts a run itself: at the person's cold start (a sign-in
//! while they have no conversation or task here yet), and when they connect
//! an app for the first time.
//!
//! The cold start opens the person's welcome conversation
//! (2026-11-28-learn-about-you, which supersedes 2026-11-21-ideas-go-to-explore
//! for it; `onboarding`): a chat turn of Magnus's own, whose suggestions
//! are its cards and Explore's ideas at once, and after it discovery.
//!
//! An app's first connection opens no conversation (2026-11-21-ideas-go-to-explore;
//! owner: "Put them in Explore, no new threads"). It runs as Magnus's own
//! background work, as a review does, under the review's instructions and
//! its text (`instructions/opener-app.md`). Its `suggest` calls are
//! `suggestion` items, shown in the For you section of the person's Explore
//! page, and once it ends the person gets one notice that ideas are there
//! (`tell_ideas`). Each opener starts once ever (a derived id), off the request
//! that caused it, and not while the kill switch is on. A conversation an
//! opener opened before 2026-11-21 still reads as one (`Opener`, `title`).

use crate::chat::derived;
use crate::events::Opener;
use crate::kernel::{Kernel, NewRun};
use crate::run::{OPENER, OPENER_APP};
use serde_json::json;
use std::sync::Arc;

/// One opener starts at a time, so two sign-ins at once start one.
static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What a conversation an opener opened before 2026-11-21 is called, and
/// an opener's run is named in the run inspector.
pub fn title(o: &Opener) -> String {
    match o.app_title.as_deref().or(o.app.as_deref()) {
        Some(app) => format!("What I could take over in {app}"),
        None => "What I could take over".into(),
    }
}

impl Kernel {
    /// After a sign-in: the person's cold start, when they have nothing here yet.
    pub fn open_after_sign_in(self: &Arc<Self>, person: &str) {
        if !self.read(|s| s.tasks.values().any(|t| t.person == person) || s.thread_extras.branches().values().any(|b| b.person == person)) {
            self.open(person, None);
        } else {
            self.discover_if_due(person);
        }
    }

    /// After an app is connected: its first connection by this person,
    /// never a reconnection.
    pub fn open_after_connect(self: &Arc<Self>, person: &str, app: &str) {
        // A workspace's sign-in has no Magnus chat of its own to open in.
        if crate::team::sign_in::is_workspace_owner(person) {
            return;
        }
        if self.read(|s| s.apps.connections(person, app)) == Some(1) {
            self.open(person, Some(app));
        }
    }

    /// Start it in the background: the sign-in or the connection does not
    /// wait for the model.
    fn open(self: &Arc<Self>, person: &str, app: Option<&str>) {
        if !self.cfg.proposals.openers || self.read(|s| s.vault.kill_switch()) {
            return;
        }
        let (k, person, app) = (self.clone(), person.to_string(), app.map(String::from));
        tokio::spawn(async move {
            match k.start_opener(&person, app.as_deref()).await {
                Err(e) if !crate::halts::is_refusal(&e) => tracing::warn!("could not start an opener for {person}: {e:#}"),
                _ => {}
            }
        });
    }

    async fn start_opener(self: &Arc<Self>, person: &str, app: Option<&str>) -> anyhow::Result<()> {
        let key = match app {
            Some(a) => format!("opener:{person}:app:{a}"),
            None => crate::onboarding::cold_start_key(person),
        };
        let (task, run) = (derived("task", &key), derived("run", &key));
        let _one = STARTING.lock().await;
        // Started before, even if the conversation it opened before
        // 2026-11-21 was deleted since.
        if self.read(|s| s.tasks.contains_key(&task) || s.openers.contains(&(person.to_string(), task.clone()))) {
            return Ok(());
        }
        // The cold start: the welcome conversation.
        let Some(app) = app else { return self.open_welcome(person, task, run).await };
        let app_title = self.all_connectors().into_iter().find(|(c, _)| c.name == app).and_then(|(c, _)| c.title).unwrap_or_else(|| crate::connectors::title(app));
        let text = OPENER_APP.replace("{app}", &app_title);
        let title = title(&Opener { app: Some(app.to_string()), app_title: Some(app_title) });
        let o = NewRun { ids: Some((task, run)), title: Some(title), ..Default::default() };
        // Magnus's own background work, as a review is: no conversation.
        self.create_run("review", person, text, vec![], o).await?;
        Ok(())
    }

    /// After Magnus's own background work ends (an opener or a review):
    /// one notice when it left ideas in Explore, however many, and none
    /// when it left none. Sent once for a run, whichever end calls it.
    pub(crate) async fn tell_ideas(&self, run: &str) -> anyhow::Result<()> {
        let Some((person, n)) = self.read(|s| {
            let r = s.runs.get(run).filter(|_| crate::run::kind::RunKind::of(s, run) == crate::run::kind::RunKind::Review)?;
            let told = s.inbox.items().values().any(|i| i.person == r.person && i.details["reason"] == IDEAS && i.details["run"] == run);
            let n = s.inbox.items().values().filter(|i| i.kind == "suggestion" && i.resolution.is_none() && i.run.as_deref() == Some(run)).count();
            (!told && n > 0).then(|| (r.person.clone(), n))
        }) else {
            return Ok(());
        };
        let summary = if n == 1 { "Magnus has an idea for you in Explore".to_string() } else { format!("Magnus has {n} ideas for you in Explore") };
        // The kernel's own notice, of no task: what a background run leaves
        // in front of its person is only what it made (`background_work`).
        let notice = self.notice_to(None, None, person, summary, json!({ "reason": IDEAS, "run": run, "ideas": n }));
        self.emit("kernel", notice).await?;
        Ok(())
    }

    /// On-demand Explore scan: starts a fresh background `Review` run for
    /// `person` that reads their connected apps and leaves `suggestion` items
    /// in Explore's For you (opening no conversation). Returns `Ok(false)` if
    /// the kill switch is on or a review scan is already running for `person`.
    pub async fn scan_for_ideas(self: &Arc<Self>, person: &str) -> anyhow::Result<bool> {
        if self.read(|s| s.vault.kill_switch()) {
            return Ok(false);
        }
        let _one = STARTING.lock().await;
        let already_running = self.read(|s| {
            s.runs.values().any(|r| r.person == person && r.status == crate::state::Status::Running && crate::run::kind::RunKind::of(s, &r.id) == crate::run::kind::RunKind::Review)
        });
        if already_running {
            return Ok(false);
        }
        let (task, run) = (crate::kernel::new_id("task"), crate::kernel::new_id("run"));
        let title = title(&Opener { app: None, app_title: None });
        let o = NewRun { ids: Some((task, run)), title: Some(title), ..Default::default() };
        self.create_run("review", person, OPENER.to_string(), vec![], o).await?;
        Ok(true)
    }
}

/// A notice's reason when ideas are waiting in Explore.
pub const IDEAS: &str = "ideas";
