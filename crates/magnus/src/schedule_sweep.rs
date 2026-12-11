//! The sweep's work on people's schedules: what to do is decided from state
//! alone (`ends`, `holds`, `firings`), and the kernel only carries the steps
//! out (`Kernel::sweep_schedules`). The phases are planned one after another,
//! each from the state the last one's steps left, as the sweep always did:
//! a schedule that ends is not held or fired, one held is not fired.
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::start::{Given, Origin, Start};
use crate::state::{Schedule, State};
use chrono::{DateTime, Utc};
use std::sync::Arc;

/// One thing the sweep does with a schedule.
#[derive(Clone, Debug)]
pub enum Step {
    /// Past its end or out of runs: it is over, and its person is told.
    End { schedule: Schedule, why: String },
    /// Its run waits on its person: it pauses until they answer.
    Hold { schedule: Schedule, task: String, why: String },
    /// Held on a run that no longer waits: the hold lifts, if still so when
    /// the step is carried out. It goes on unless paused for another reason.
    Release { id: String },
    /// Due, but its last run is open: this firing starts nothing.
    Skip { schedule: Schedule, task: String, why: String },
    /// Due, but too many runs in a row failed: it pauses until its person looks.
    PauseFailures { schedule: Schedule, why: String },
    /// Due: it starts its run.
    Fire { schedule: Schedule },
}

/// Schedules past their end or out of runs.
pub fn ends(s: &State, now: DateTime<Utc>) -> Vec<Step> {
    s.arrangements.schedules().values().filter_map(|x| x.finished(now).map(|why| Step::End { schedule: x.clone(), why })).collect()
}

/// A schedule whose run waits on a person pauses until that person answers
/// (owner, 2026-10-30: without it, it acts without the authority or the
/// information it needs). The hold then lifts by itself; any other reason
/// it is paused for stays (`PauseCause`).
pub fn holds(s: &State) -> Vec<Step> {
    let mut held_by_schedule: std::collections::HashMap<&str, (String, String)> = std::collections::HashMap::new();
    for t in s.tasks.values() {
        let Some(sid) = t.schedule.as_deref() else {
            continue;
        };
        if held_by_schedule.contains_key(sid) {
            continue;
        }
        let Some(r) = s.runs.get(&t.run_id).filter(|r| r.ended_at.is_none() && r.status == crate::state::Status::Suspended) else {
            continue;
        };
        let reason = r.reason.as_deref().unwrap_or("someone");
        if !["timer", "update"].contains(&reason) && !crate::halts::is_kill(reason) {
            held_by_schedule.insert(sid, (t.task_id.clone(), format!("its last run is waiting on you ({reason})")));
        }
    }
    let mut hold = vec![];
    let mut release = vec![];
    for x in s.arrangements.schedules().values() {
        match (held_by_schedule.remove(x.id.as_str()), x.held()) {
            (Some((task, why)), false) if x.paused.is_none() && x.ended.is_none() => hold.push(Step::Hold { schedule: x.clone(), task, why }),
            (None, true) => release.push(Step::Release { id: x.id.clone() }),
            _ => {}
        }
    }
    hold.extend(release);
    hold
}

/// The schedules due at `now`, and what each does. `pause_after_failures`
/// of 0 never pauses one.
pub fn firings(s: &State, now: DateTime<Utc>, pause_after_failures: u32) -> Vec<Step> {
    crate::halts::due_schedules(s, now).into_iter().map(|sc| firing(s, sc, pause_after_failures)).collect()
}

fn firing(s: &State, sc: Schedule, n: u32) -> Step {
    // Not while its last run is open: running, or waiting on someone. Runs
    // that pile up waiting flood the inbox (2026-10-30: 75 runs of one test
    // schedule).
    if let Some((task, why)) = s.open_run_of(&sc.id) {
        return Step::Skip { schedule: sc, task, why };
    }
    // Too many failures in a row: it stops spending until its person looks.
    if n > 0 && s.failures_in_a_row(&sc.id) >= n {
        return Step::PauseFailures { schedule: sc, why: format!("its last {n} runs failed") };
    }
    Step::Fire { schedule: sc }
}

impl Kernel {
    /// One sweep over people's schedules: each phase planned from the state
    /// the one before left, then carried out.
    pub(crate) async fn sweep_schedules(self: &Arc<Self>, now: DateTime<Utc>) {
        for step in self.read(|s| ends(s, now)) {
            self.carry_out_schedule_step(step).await;
        }
        for step in self.read(holds) {
            self.carry_out_schedule_step(step).await;
        }
        let n = self.cfg.schedules.pause_after_failures;
        for step in self.read(|s| firings(s, now, n)) {
            self.carry_out_schedule_step(step).await;
        }
    }

    async fn carry_out_schedule_step(self: &Arc<Self>, step: Step) {
        match step {
            Step::End { schedule: sc, why } => {
                let title = self.schedule_title_for_notice(&sc).await;
                let notice = self.notice_to(
                    None,
                    None,
                    sc.person.clone(),
                    format!("A schedule ended: {title}"),
                    serde_json::json!({ "reason": "schedule_ended", "evidence": { "schedule": sc.id, "why": why } }),
                );
                self.tell(vec![("kernel", Ev::ScheduleEnded(crate::events::ScheduleEndedPayload { id: sc.id.clone(), reason: why, run: None })), ("kernel", notice)]).await;
            }
            Step::Hold { schedule: sc, task, why } => {
                let title = self.schedule_title_for_notice(&sc).await;
                let notice = self.notice_to(
                    Some(task.clone()),
                    None,
                    sc.person.clone(),
                    format!("A schedule paused until you answer its run: {title}"),
                    serde_json::json!({ "reason": "schedule_paused", "evidence": { "schedule": sc.id, "why": why, "task": task } }),
                );
                self.tell(vec![
                    (
                        "kernel",
                        Ev::SchedulePaused(crate::events::SchedulePausedPayload { id: sc.id.clone(), reason: why, task: Some(task), admin: false, source: None, turn: None }),
                    ),
                    ("kernel", notice),
                ])
                .await;
            }
            Step::Release { id } => {
                #[cfg(debug_assertions)]
                self.release_gate(&id).await;
                // The hold's end was read before the notifications above
                // went out. Only a hold on a run that no longer waits is
                // lifted (#318); the release lifts that cause alone, so a
                // pause that landed since stays.
                let ended = self.read(|s| s.held_by_person(&id).is_none());
                let held_pause = self.read(|s| s.arrangements.schedules().get(&id).is_some_and(|x| x.held()));
                if ended && held_pause {
                    let _ = self.emit("kernel", Ev::ScheduleResumed(crate::events::ScheduleResumedPayload { id, source: None, turn: None })).await;
                }
            }
            Step::Skip { schedule: sc, task, why } => {
                let _ = self.emit("kernel", Ev::ScheduleSkipped { id: sc.id.clone(), task, reason: why }).await;
            }
            Step::PauseFailures { schedule: sc, why } => {
                let title = self.schedule_title_for_notice(&sc).await;
                let notice = self.notice_to(
                    None,
                    None,
                    sc.person.clone(),
                    format!("A schedule paused: {title}"),
                    serde_json::json!({ "reason": "schedule_paused", "evidence": { "schedule": sc.id, "why": why } }),
                );
                self.tell(vec![
                    ("kernel", Ev::SchedulePaused(crate::events::SchedulePausedPayload { id: sc.id.clone(), reason: why, task: None, admin: false, source: None, turn: None })),
                    ("kernel", notice),
                ])
                .await;
            }
            Step::Fire { schedule: sc } => self.fire_schedule(sc).await,
        }
    }

    async fn fire_schedule(self: &Arc<Self>, sc: Schedule) {
        // A scheduled task acts for the person who set it up (K54), within
        // the schedule's budget. Its runs start in the project the schedule
        // is in now. What it asks, and the scope its person confirmed,
        // recalled for them; a recall that fails is a firing that failed.
        let started = match self.words_of(&sc.person, sc.seq).await {
            Ok(w) => {
                #[cfg(debug_assertions)]
                self.sweep_gate(&sc.id).await;
                // Cancelled or paused while its words were recalled: no run
                // starts for a schedule that is gone or paused now (behavior
                // spec: cancelling stops future runs and any run in flight;
                // pausing stops future runs). No await stands between this
                // recheck and the creation below.
                if !self.read(|s| s.arrangements.schedules().get(&sc.id).is_some_and(|x| x.paused.is_none() && x.ended.is_none())) {
                    return;
                }
                let prompt_text = w.text(sc.seq).to_string();
                let is_system = sc.system || crate::outcomes::is_heartbeat_text(w.title(sc.seq).as_deref(), &prompt_text);
                // The heartbeat is retired (owner, 2026-11-25): the built-in
                // reviews do its checks. One still set up ends here instead
                // of running.
                if is_system {
                    self.retire_heartbeat(&sc).await;
                    return;
                }
                self.start_schedule(&sc, prompt_text, w.opt(sc.seq, "scope")).await
            }
            Err(e) => Err(e),
        };
        if let Err(e) = started {
            tracing::error!("schedule {}: {e:#}", sc.id);
            let title = self.schedule_title_for_notice(&sc).await;
            let notice = self.notice_to(
                None,
                None,
                sc.person.clone(),
                format!("A schedule could not start: {title}"),
                serde_json::json!({ "reason": "schedule_failed", "evidence": { "schedule": sc.id, "error": format!("{e:#}") } }),
            );
            self.tell(vec![("kernel", Ev::ScheduleFailed { id: sc.id.clone(), reason: format!("{e:#}") }), ("kernel", notice)]).await;
        }
    }

    /// Fires a schedule immediately at the person's explicit request ("Run now").
    pub(crate) async fn fire_schedule_now(self: &Arc<Self>, sc: Schedule) -> anyhow::Result<String> {
        let w = self.words_of(&sc.person, sc.seq).await?;
        let prompt_text = w.text(sc.seq).to_string();
        if sc.system || crate::outcomes::is_heartbeat_text(w.title(sc.seq).as_deref(), &prompt_text) {
            self.retire_heartbeat(&sc).await;
            anyhow::bail!("the heartbeat is retired: the built-in reviews do its checks");
        }
        self.start_schedule(&sc, prompt_text, w.opt(sc.seq, "scope")).await
    }

    /// Start `sc`'s run with its words and the scope its person confirmed,
    /// and record that it fired in the same write. The run's limit is the
    /// server's per-task budget, never one the model set on the card.
    async fn start_schedule(self: &Arc<Self>, sc: &Schedule, text: String, scope: Option<String>) -> anyhow::Result<String> {
        let given = Given { scope, ..Default::default() };
        let mut ready = self.admit(Start::new(&sc.person, text, Origin::Schedule(Box::new(sc.clone()))).given(given)).await?;
        if let Some(binding) = self.read(|s| s.workflows.schedule_binding(&sc.id).cloned()) {
            let resolved = if let Some(rid) = binding.workflow_id.strip_prefix("routine:") {
                crate::routines::by_id(rid).and_then(|r| r.workflow.clone()).map(|spec| (1u32, spec))
            } else {
                self.read(|s| s.workflows.get_saved(&sc.person, &binding.workflow_id).and_then(|w| w.spec.clone().map(|spec| (w.version, spec))))
            };
            let Some((version, spec)) = resolved else {
                anyhow::bail!("bound workflow {} no longer exists or has no specification", binding.workflow_id);
            };
            let bound_inputs = crate::workflow::bind_inputs(&spec, &binding.inputs).map_err(|e| anyhow::anyhow!(e))?;
            ready.before(
                &format!("person:{}", sc.person),
                Ev::Workflow(crate::workflow::Change::RunBound {
                    run: ready.run.clone(),
                    person: sc.person.clone(),
                    workflow_id: binding.workflow_id,
                    version,
                    spec: Some(spec),
                    inputs: serde_json::Value::Object(bound_inputs),
                }),
            );
        }
        ready.after("kernel", Ev::ScheduleFired { id: sc.id.clone(), task: ready.task.clone() });
        let (task, _) = self.go(ready).await?;
        Ok(task)
    }

    /// Ends a heartbeat (a system schedule) instead of running it, and tells
    /// its person once why it is gone.
    async fn retire_heartbeat(self: &Arc<Self>, sc: &Schedule) {
        let title = self.schedule_title_for_notice(sc).await;
        let notice = self.notice_to(
            None,
            None,
            sc.person.clone(),
            format!("A schedule ended: {title}"),
            serde_json::json!({ "reason": "schedule_ended", "evidence": { "schedule": sc.id, "why": HEARTBEAT_RETIRED } }),
        );
        self.tell(vec![("kernel", Ev::ScheduleEnded(crate::events::ScheduleEndedPayload { id: sc.id.clone(), reason: HEARTBEAT_RETIRED.into(), run: None })), ("kernel", notice)])
            .await;
    }
}

/// Why a heartbeat ended (decisions/2026-11-26-the-heartbeat-is-retired.md).
pub const HEARTBEAT_RETIRED: &str = "the heartbeat is retired: the built-in reviews already check your apps, approvals and work";
