//! A team-agent run as releases before 2026-11-22 recorded one, for the
//! tests of what still reads one: no path starts one now
//! (2026-11-22-retire-team-agent-runs), and the log keeps those it holds.
use super::RecordedRun;
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::start::{Origin, Start};
use anyhow::Result;
use std::sync::Arc;

impl Kernel {
    /// `person`'s request in `channel`, recorded as an older release's team
    /// run: its task and its shared threads in one write, as those releases did.
    pub(super) async fn recorded_run(self: &Arc<Self>, workspace: &str, channel: &str, person: &str, text: &str) -> Result<(String, String)> {
        let mut ready = self.admit(Start::new(person, text, Origin::Request { by: person.into() })).await?;
        let task = ready.task.clone();
        let shared = RecordedRun {
            workspace: workspace.into(),
            channel: channel.into(),
            thread: None,
            task: task.clone(),
            requester: person.into(),
            history: String::new(),
            sub: false,
            outside: false,
        };
        let by = ready.by().to_string();
        ready.after(&by, Ev::Shared(shared.into()));
        self.go(ready).await
    }
}
