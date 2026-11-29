//! A team-agent run as releases before 2026-11-22 recorded one, for the
//! tests of what still reads one: no path starts one now
//! (2026-11-22-retire-team-agent-runs), and the log keeps those it holds.
use super::RecordedRun;
use crate::events::Ev;
use crate::kernel::{Admitted, Kernel, NewRun};
use anyhow::Result;
use std::sync::Arc;

impl Kernel {
    /// `person`'s request in `channel`, recorded as an older release's team
    /// run: its task and its shared threads in one write, as those releases did.
    pub(super) async fn recorded_run(self: &Arc<Self>, workspace: &str, channel: &str, person: &str, text: &str) -> Result<(String, String)> {
        let actor = format!("person:{person}");
        let Admitted { task, run, mut evs, .. } = self.admit_new(&actor, person, text.to_string(), vec![], NewRun::default()).await?;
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
        evs.push(Ev::Shared(shared.into()));
        self.emit_all(evs.into_iter().map(|e| (actor.as_str(), e)).collect()).await?;
        self.wake(&run);
        Ok((task, run))
    }
}
