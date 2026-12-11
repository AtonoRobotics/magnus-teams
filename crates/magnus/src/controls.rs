//! Tasks and schedules under control (behavior spec, Tasks and schedules in
//! conversation): list and get tasks and schedules, cancel a task, and
//! pause, resume, edit and cancel a schedule. The same operations serve the
//! app's buttons and Magnus in a conversation, so the two cannot disagree.
//! The layered policy decides who controls what (#266): by default a
//! person controls their own, and the owner and admins control anyone's.

use crate::config::Person;
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::people::Authority;
use crate::state::{Run, Schedule, State as Projection, Task};
use crate::tools::Label;
use serde_json::{json, Value};

/// Why a schedule its person stopped has ended, as its card shows it.
pub const STOPPED_BY_PERSON: &str = "you stopped it";

/// Why a control was not done: the person sees "no such" for what is not
/// theirs, so its existence is not told; a policy denial of what they can
/// see names the policy, so a narrowing is answerable.
#[derive(Debug, PartialEq)]
pub enum Refused {
    NotFound(&'static str),
    Denied(String),
    Conflict(String),
    Invalid(String),
    Failed(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::NotFound(what) => write!(f, "no such {what}"),
            Refused::Denied(m) | Refused::Conflict(m) | Refused::Invalid(m) | Refused::Failed(m) => f.write_str(m),
        }
    }
}

/// Whether `who`, with their `authority` on the server, may control what
/// `owner` owns: their own, and anyone's for an owner or admin.
fn may_control(who: &Person, authority: Authority, owner: &str) -> bool {
    who.id == owner || authority.administers()
}

/// What an owner or admin may do to another person's task or schedule: stop
/// it, and lift a suspension an admin put on it. Editing, resuming what its
/// person paused and deleting stay that person's.
const OTHERS_MAY: &[&str] = &["cancel_task", "pause_schedule", "resume_schedule"];

/// What a task's row says that is its person's: left out of a row someone
/// else reads.
const OTHERS_WORDS: &[&str] = &["summary", "review", "cannot_be_undone", "already_done", "possibly_done"];

/// What a control's event records about how it was done (#267): the chat
/// run did it, or the app's button did.
fn sources(turn: Option<&str>) -> (Option<String>, Option<String>) {
    match turn {
        Some(turn) => (Some("conversation".into()), Some(turn.into())),
        None => (Some("button".into()), None),
    }
}

/// Whether `who` may `op` the `kind` (`"Task"`, `"Schedule"`) `id` owned
/// by `owner`: the layered policy decides (#266). A denial of a row they
/// can see is honest; of one they cannot, it reads as not found, as
/// today. A policy that fails to evaluate falls back to today's fixed
/// rule, so one broken layer cannot stop every control in the place.
async fn control_check(client: &Kernel, who: &Person, op: &str, kind: &str, id: &str, owner: &str, what: &'static str) -> Result<(), Refused> {
    // Someone else's work is stopped, never changed (spec rev 145, Agents:
    // "An admin can pause or stop any one of them"), whatever a layer allows.
    if who.id != owner && !OTHERS_MAY.contains(&op) {
        return Err(Refused::NotFound(what));
    }
    let authority = client.authority(who).await;
    let policies = client.read(|s| s.org.policies().clone());
    let t = crate::policy::ControlFacts { op, kind, id, owner };
    match crate::policy::control_allowed(&policies, who, authority, &t) {
        Ok(_) => Ok(()),
        Err(crate::policy::ControlDeny::Forbidden(m)) if may_control(who, authority, owner) => Err(Refused::Denied(m)),
        Err(crate::policy::ControlDeny::Broken(_)) if may_control(who, authority, owner) => Ok(()),
        Err(_) => Err(Refused::NotFound(what)),
    }
}

/// One task's row for lists and get: status, result, what it did.
fn task_row(t: &Task, r: &Run) -> Value {
    json!({ "id": t.task_id, "person": t.person, "status": crate::api::status_str(r.status), "created_at": t.created_at, "schedule": t.schedule, "summary": r.summary, "review": t.review })
}

/// One schedule's row for lists and get, with its latest run.
fn schedule_row(s: &Projection, x: &Schedule) -> Value {
    let latest_task = s.tasks.values().filter(|t| t.schedule.as_deref() == Some(&x.id)).max_by_key(|t| t.created_at);
    schedule_row_with_latest(s, x, latest_task)
}

fn schedule_row_with_latest(s: &Projection, x: &Schedule, latest_task: Option<&Task>) -> Value {
    let latest =
        latest_task.and_then(|t| s.runs.get(&t.run_id).map(|r| json!({ "task": t.task_id, "status": crate::api::status_str(r.status), "at": t.created_at, "summary": r.summary })));
    json!({
        "id": x.id, "person": x.person, "every_minutes": x.every_minutes, "daily_at": x.daily_at, "until": x.until, "max_runs": x.max_runs,
        "runs": x.started, "paused": x.paused, "next": x.next_due(), "latest": latest,
    })
}

/// One task's row by id, however old, for `who` to control. None when
/// there is no such task or it is not theirs (#265).
fn controlled_task(s: &Projection, who: &Person, authority: Authority, id: &str) -> Option<Value> {
    let t = s.tasks.get(id).filter(|t| may_control(who, authority, &t.person))?;
    s.runs.get(&t.run_id).map(|r| task_row(t, r))
}

/// One schedule's row by id for `who` to control (#265).
fn controlled_schedule(s: &Projection, who: &Person, authority: Authority, id: &str) -> Option<Value> {
    s.arrangements.schedules().get(id).filter(|x| may_control(who, authority, &x.person)).map(|x| schedule_row(s, x))
}

impl Kernel {
    /// The tasks `who` controls (their own; everyone's for the owner and
    /// admins), newest first.
    pub async fn tasks_for(&self, who: &Person, limit: usize) -> Vec<Value> {
        let authority = self.authority(who).await;
        let mut v: Vec<Value> = self.read(|s| {
            s.tasks
                .values()
                .filter(|t| may_control(who, authority, &t.person) && s.listed(t) && !t.background())
                .filter_map(|t| s.runs.get(&t.run_id).map(|r| task_row(t, r)))
                .collect()
        });
        v.sort_by(|a, b| b["created_at"].as_str().cmp(&a["created_at"].as_str()));
        v.truncate(limit);
        v
    }

    /// The schedules `who` controls.
    pub async fn schedules_for(&self, who: &Person) -> Vec<Value> {
        let authority = self.authority(who).await;
        self.read(|s| {
            let mut latest_by_schedule: std::collections::HashMap<&str, &Task> = std::collections::HashMap::new();
            for t in s.tasks.values() {
                if let Some(sid) = t.schedule.as_deref() {
                    latest_by_schedule
                        .entry(sid)
                        .and_modify(|cur| {
                            if t.created_at > cur.created_at {
                                *cur = t;
                            }
                        })
                        .or_insert(t);
                }
            }
            s.arrangements
                .schedules()
                .values()
                .filter(|x| may_control(who, authority, &x.person))
                .map(|x| schedule_row_with_latest(s, x, latest_by_schedule.get(x.id.as_str()).copied()))
                .collect()
        })
    }

    /// One task by id, however old: the list's row, and what its run did
    /// so far, split the way a cancel report splits it; under the same
    /// who-may-control rule, no such task when it is not theirs (#340).
    pub async fn get_task(&self, who: &Person, id: &str) -> Result<Value, Refused> {
        let authority = self.authority(who).await;
        let mut row = self.read(|s| controlled_task(s, who, authority, id)).ok_or(Refused::NotFound("task"))?;
        // The row above passed the control rule; its run is fetched as is.
        let run = self.read(|s| s.tasks.get(id).and_then(|t| s.runs.get(&t.run_id).cloned()));
        let Some(run) = run else { return Err(Refused::NotFound("task")) };
        let (cannot_be_undone, already_done, possibly_done) = self.stopped_run_report(&run);
        if let Some(o) = row.as_object_mut() {
            o.insert("cannot_be_undone".into(), json!(cannot_be_undone));
            o.insert("already_done".into(), json!(already_done));
            o.insert("possibly_done".into(), json!(possibly_done));
            if let Some(view) = &run.outcome_view {
                o.insert("outcome_view".into(), view.clone());
                let rendered = crate::sub_agents::render_deliverable(view);
                if !rendered.is_empty() {
                    o.insert("deliverable_text".into(), json!(rendered));
                }
            }
            if !run.outputs.is_empty() {
                o.insert(
                    "outputs".into(),
                    json!(run.outputs.iter().map(|(id, name, mt, size)| json!({ "id": id, "name": name, "media_type": mt, "size": size })).collect::<Vec<_>>()),
                );
            }
            o.insert("evidence".into(), self.evidence_of(&run));
        }
        Ok(row)
    }

    /// One schedule by id under the same rule (#265).
    pub async fn get_schedule(&self, who: &Person, id: &str) -> Result<Value, Refused> {
        let authority = self.authority(who).await;
        self.read(|s| controlled_schedule(s, who, authority, id)).ok_or(Refused::NotFound("schedule"))
    }

    /// Cancel a task: its run stops, the cancellation is in the log, and
    /// the answer says what it had already done, the changes that cannot be
    /// undone first.
    pub async fn cancel_task(&self, who: &Person, id: &str, turn: Option<&str>) -> Result<Value, Refused> {
        let found = self.read(|s| s.tasks.get(id).and_then(|t| s.runs.get(&t.run_id).map(|r| (t.person.clone(), r.clone()))));
        let Some((owner, run)) = found else { return Err(Refused::NotFound("task")) };
        control_check(self, who, "cancel_task", "Task", id, &owner, "task").await?;
        if run.status.terminal() {
            return Err(Refused::Conflict(format!("the task has already ended ({})", crate::api::status_str(run.status))));
        }
        let (source, turn_ev) = sources(turn);
        let actor = format!("person:{}", who.id);
        let mut evs = vec![(actor.as_str(), Ev::Cancelled { run: run.id.clone(), source, turn: turn_ev })];
        // Stopped by someone else: its person is told who, at once.
        if who.id != owner {
            let said = format!("{} stopped your task", who.name);
            evs.push(("kernel", self.notice_to(Some(id.into()), Some(run.id.clone()), owner.clone(), said, json!({ "reason": "stopped_by_admin", "by": who.id }))));
        }
        // Its sub-agents end with it, in the same write (`run_end`).
        self.cancel_tree(&run.id, evs).await.map_err(|e| Refused::Failed(format!("{e:#}")))?;
        // It may have ended on its own as the cancel was recorded: then the
        // cancel changed nothing, and the person is told how it ended.
        let now = self.read(|s| s.runs.get(&run.id).map(|r| r.status));
        if let Some(st) = now.filter(|st| *st != crate::state::Status::Cancelled) {
            return Err(Refused::Conflict(format!("the task has already ended ({})", crate::api::status_str(st))));
        }
        // Reported from the run as it is now: results recorded while it
        // stopped read done, not possibly done.
        let now = self.read(|s| s.runs.get(&run.id).cloned()).unwrap_or(run);
        if who.id != owner {
            // What another person's work did is theirs to read.
            return Ok(json!({ "cancelled": id }));
        }
        let (cannot_be_undone, already_done, possibly_done) = self.stopped_run_report(&now);
        Ok(json!({
            "cancelled": id,
            "cannot_be_undone": cannot_be_undone,
            "already_done": already_done,
            "possibly_done": possibly_done,
        }))
    }

    /// What a stopped run had done, for cancel reports: confirmed done
    /// split by reversibility, plus what may have happened — still in
    /// flight or outcome unknown — irreversible first.
    fn stopped_run_report(&self, run: &crate::state::Run) -> (Vec<String>, Vec<String>, Vec<String>) {
        let mut done_irr = vec![];
        let mut done_rev = vec![];
        let mut maybe_irr = vec![];
        let mut maybe_rev = vec![];
        for i in run.intents.values() {
            let Some(f) = crate::boundary::facts(self, &i.tool).filter(|f| f.risk.changes_state()) else { continue };
            let name = i.tool.replace("__", ": ").replace('_', " ");
            let irr = matches!(f.risk, crate::tools::Risk::Irreversible | crate::tools::Risk::Financial);
            match report_class(i.result.as_ref()) {
                ReportClass::Done if irr => done_irr.push(name),
                ReportClass::Done => done_rev.push(name),
                ReportClass::Possibly if irr => maybe_irr.push(name),
                ReportClass::Possibly => maybe_rev.push(name),
                ReportClass::Skip => {}
            }
        }
        let mut possibly_done = maybe_irr;
        possibly_done.extend(maybe_rev);
        (done_irr, done_rev, possibly_done)
    }

    async fn schedule_owned(&self, who: &Person, id: &str, op: &str) -> Result<crate::state::Schedule, Refused> {
        let sc = self.read(|s| s.arrangements.schedules().get(id).cloned()).ok_or(Refused::NotFound("schedule"))?;
        control_check(self, who, op, "Schedule", id, &sc.person, "schedule").await?;
        Ok(sc)
    }

    /// Pause a schedule: no more runs start until it is resumed; a run
    /// already going goes on. Pausing one held on its waiting run keeps
    /// the person's pause: the hold's end lifts only the hold. An admin's
    /// suspension is not paused over.
    pub async fn pause_schedule(&self, who: &Person, id: &str, turn: Option<&str>) -> Result<(), Refused> {
        let sc = self.schedule_owned(who, id, "pause_schedule").await?;
        if sc.ended.is_some() {
            return Err(Refused::Conflict("the schedule has ended".into()));
        }
        if sc.paused_by_admin {
            return Err(Refused::Conflict("it is suspended by an admin: only an admin lifts it".into()));
        }
        if sc.paused_for_person() {
            return Err(Refused::Conflict("the schedule is already paused".into()));
        }
        let reason = if who.id == sc.person { "Paused by you".to_string() } else { format!("Paused by {}", who.name) };
        let (source, turn_ev) = sources(turn);
        let actor = format!("person:{}", who.id);
        let mut evs = vec![(
            actor.as_str(),
            Ev::SchedulePaused(crate::events::SchedulePausedPayload { id: id.into(), reason: reason.clone(), task: None, admin: false, source, turn: turn_ev }),
        )];
        if who.id != sc.person {
            evs.push((
                "kernel",
                self.notice_to(None, None, sc.person.clone(), format!("{reason}: one of your schedules"), json!({ "reason": "paused_by_admin", "by": who.id, "schedule": id })),
            ));
        }
        self.emit_all(evs).await.map_err(|e| Refused::Failed(format!("{e:#}")))?;
        Ok(())
    }

    /// Resume a schedule its person paused. An admin's suspension is
    /// lifted only by an admin (or the owner), here or in the console.
    pub async fn resume_schedule(&self, who: &Person, id: &str, turn: Option<&str>) -> Result<(), Refused> {
        let sc = self.schedule_owned(who, id, "resume_schedule").await?;
        if sc.ended.is_some() {
            return Err(Refused::Conflict("the schedule has ended".into()));
        }
        if sc.paused.is_none() {
            return Err(Refused::Conflict("the schedule is not paused".into()));
        }
        if sc.paused_by_admin && !self.authority(who).await.administers() {
            return Err(Refused::Conflict("it is suspended by an admin: only an admin lifts it".into()));
        }
        if who.id != sc.person && !sc.paused_by_admin {
            return Err(Refused::Denied("only its person resumes what they paused".into()));
        }
        // Held on its waiting run alone: answering it is what lifts that.
        if who.id == sc.person && !sc.paused_for_person() && !sc.paused_by_admin {
            return Err(Refused::Conflict("its run is waiting on you: answer it, or resume or cancel that task, and the schedule goes on".into()));
        }
        let (source, turn_ev) = sources(turn);
        let actor = format!("person:{}", who.id);
        let mut evs = vec![(actor.as_str(), Ev::ScheduleResumed(crate::events::ScheduleResumedPayload { id: id.into(), source, turn: turn_ev }))];
        evs.extend(self.clear_schedule_notices(&sc.person, id));
        self.emit_all(evs).await.map_err(|e| Refused::Failed(format!("{e:#}")))?;
        Ok(())
    }

    /// Cancel a schedule: no more runs, and a run of it still going stops.
    /// An ended schedule is only deleted: it starts no more runs anyway,
    /// and its last run, which can still be going, goes on (#452).
    pub async fn cancel_schedule(&self, who: &Person, id: &str, turn: Option<&str>) -> Result<Value, Refused> {
        let sc = self.schedule_owned(who, id, "cancel_schedule").await?;
        let going = if sc.ended.is_some() { vec![] } else { self.schedule_runs_going(id) };
        let (source, turn_ev) = sources(turn);
        let actor = format!("person:{}", who.id);
        let mut evs = vec![(actor.as_str(), Ev::ScheduleRemoved(crate::events::ScheduleRemovedPayload { id: id.into(), source, turn: turn_ev }))];
        evs.extend(self.clear_schedule_notices(&sc.person, id));
        self.emit_all(evs).await.map_err(|e| Refused::Failed(format!("{e:#}")))?;
        let (stopped, runs) = self.stop_schedule_runs(who, &going, turn).await;
        Ok(json!({ "cancelled": id, "runs_stopped": stopped, "runs": runs }))
    }

    /// Stop a schedule: no more runs, and a run of it still going stops,
    /// but the schedule stays, ended, with its runs, as one that reached
    /// its end does. Deleting it (`cancel_schedule`) is what removes it
    /// (owner, 2026-11-23).
    pub async fn stop_schedule(&self, who: &Person, id: &str) -> Result<Value, Refused> {
        let sc = self.schedule_owned(who, id, "cancel_schedule").await?;
        if sc.ended.is_some() {
            return Err(Refused::Conflict("the schedule has already ended".into()));
        }
        let going = self.schedule_runs_going(id);
        let ended = Ev::ScheduleEnded(crate::events::ScheduleEndedPayload { id: id.into(), reason: STOPPED_BY_PERSON.into(), run: None });
        let actor = format!("person:{}", who.id);
        let mut evs = vec![(actor.as_str(), ended)];
        evs.extend(self.clear_schedule_notices(&sc.person, id));
        self.emit_all(evs).await.map_err(|e| Refused::Failed(format!("{e:#}")))?;
        let (stopped, runs) = self.stop_schedule_runs(who, &going, None).await;
        Ok(json!({ "stopped": id, "runs_stopped": stopped, "runs": runs }))
    }

    /// Dismiss any open `schedule_*` notices tied to `schedule_id` once the
    /// person acts on the schedule so stale routine notifications disappear.
    fn clear_schedule_notices(&self, person: &str, schedule_id: &str) -> Vec<(&'static str, Ev)> {
        self.read(|s| {
            s.inbox
                .items()
                .values()
                .filter(|i| {
                    i.person == person
                        && i.resolution.is_none()
                        && i.kind == "notice"
                        && i.details["reason"].as_str().is_some_and(|r| r.starts_with("schedule_") || r == "paused_by_admin")
                        && (i.details["schedule"].as_str() == Some(schedule_id) || i.details["evidence"]["schedule"].as_str() == Some(schedule_id))
                })
                .map(|i| ("kernel", Ev::ItemResolved { id: i.id.clone(), decision: "dismiss".into(), scope: None, text: None }))
                .collect()
        })
    }

    /// The (task, run) of each run of a schedule still going.
    fn schedule_runs_going(&self, id: &str) -> Vec<(String, String)> {
        self.read(|s| {
            s.tasks
                .values()
                .filter(|t| t.schedule.as_deref() == Some(id))
                .filter_map(|t| s.runs.get(&t.run_id))
                .filter(|r| !r.status.terminal())
                .map(|r| (r.task.clone(), r.id.clone()))
                .collect()
        })
    }

    /// Stop each run of a schedule that was going: how many stopped, and
    /// what each had done (#263).
    async fn stop_schedule_runs(&self, who: &Person, going: &[(String, String)], turn: Option<&str>) -> (usize, Vec<Value>) {
        let mut runs = vec![];
        let mut stopped = 0;
        for (task, run) in going {
            let (source, turn_ev) = sources(turn);
            // Its sub-agents, which carry no schedule of their own, end with it.
            let actor = format!("person:{}", who.id);
            if self.cancel_tree(run, vec![(actor.as_str(), Ev::Cancelled { run: run.clone(), source, turn: turn_ev })]).await.is_ok() {
                stopped += 1;
                if let Some(now) = self.read(|s| s.runs.get(run).cloned()) {
                    let (cannot_be_undone, already_done, possibly_done) = self.stopped_run_report(&now);
                    runs.push(json!({ "task": task, "run": run, "cannot_be_undone": cannot_be_undone, "already_done": already_done, "possibly_done": possibly_done }));
                }
            }
        }
        (stopped, runs)
    }

    /// Change when a schedule runs and when it ends. What each run does
    /// stays: to change that, cancel it and set up another.
    pub async fn edit_schedule(&self, who: &Person, id: &str, b: &Value, turn: Option<&str>) -> Result<Value, Refused> {
        let sc = self.schedule_owned(who, id, "edit_schedule").await?;
        let timing = ["every_minutes", "daily_at", "weekdays_at", "weekly_at", "monthly_at", "once_at"].iter().any(|k| b.get(*k).is_some_and(|v| !v.is_null()));
        let (every_minutes, daily_at) =
            if timing { crate::cadence::rule_of(b, self.cfg.schedules.min_every_minutes).map_err(Refused::Invalid)? } else { (sc.every_minutes, sc.daily_at.clone()) };
        let (until, max_runs) = crate::api::end_for(b).map_err(Refused::Invalid)?;
        let until = if b.get("until").is_some() { until } else { sc.until };
        let max_runs = if b.get("max_runs").is_some() { max_runs } else { sc.max_runs };
        if max_runs.is_some_and(|m| m <= sc.started) {
            return Err(Refused::Invalid(format!("it has already run {} times", sc.started)));
        }
        let next_accounts = crate::api::parse_allowed_accounts(b).map_err(Refused::Invalid)?;
        let (source, turn_ev) = sources(turn);
        let actor = format!("person:{}", who.id);
        let mut evs = vec![(
            actor.as_str(),
            Ev::ScheduleChanged(crate::events::ScheduleChangedPayload { id: id.into(), every_minutes, daily_at: daily_at.clone(), until, max_runs, source, turn: turn_ev }),
        )];
        if let Some(ref allowed_accounts) = next_accounts {
            evs.push((actor.as_str(), Ev::ScheduleAccountsSet(crate::events::ScheduleAccountsSetPayload { id: id.into(), allowed_accounts: allowed_accounts.clone() })));
        }
        evs.extend(self.clear_schedule_notices(&sc.person, id));
        self.emit_all(evs).await.map_err(|e| Refused::Failed(format!("{e:#}")))?;
        let allowed_accounts = self.read(|s| s.arrangements.allowed_accounts(id).to_vec());
        // The zone its daily time is read in, named (`cadence::zone_of`).
        let zone = self.read(|s| s.identity.zone(&sc.person)).name(&self.cfg.server_zone);
        Ok(json!({ "id": id, "every_minutes": every_minutes, "daily_at": daily_at, "time_zone": zone, "until": until, "max_runs": max_runs, "allowed_accounts": allowed_accounts }))
    }

    /// A list `who` asked for, with other people's rows in it carrying no
    /// words: what each run said it did and what it did are that person's,
    /// which a Magnus admin supports but never reads (the owner,
    /// 2026-11-11). The rest stays, so the owner and admins can still stop
    /// someone's work for the server's safety.
    pub(crate) async fn as_policy_allows(&self, who: &Person, mut rows: Vec<Value>) -> Result<Vec<Value>, Refused> {
        for r in rows.iter_mut().filter(|r| r["person"] != who.id.as_str()) {
            if let Some(o) = r.as_object_mut() {
                for k in OTHERS_WORDS {
                    o.remove(*k);
                }
            }
            if let Some(o) = r["latest"].as_object_mut() {
                o.remove("summary");
            }
        }
        Ok(rows)
    }

    /// What a list or get of tasks or schedules carries (invariant 4): a
    /// summary is the words of the run that wrote it, so the answer is
    /// labelled as each run whose summary it returned, and names the apps
    /// those runs read private data from. A row with no summary says
    /// nothing a run wrote.
    pub fn listed_taint(&self, listed: &Value) -> (Label, Vec<String>) {
        let tasks = listed["tasks"].as_array().into_iter().flatten().chain(std::iter::once(&listed["task"])).filter(|r| r["summary"].is_string()).filter_map(|r| r["id"].as_str());
        let latest = listed["schedules"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|x| &x["latest"])
            .chain(std::iter::once(&listed["schedule"]["latest"]))
            .filter(|r| r["summary"].is_string())
            .filter_map(|r| r["task"].as_str());
        let ids: Vec<&str> = tasks.chain(latest).collect();
        self.read(|s| {
            let mut label = Label::PRINCIPAL;
            let mut from = std::collections::BTreeSet::new();
            for r in ids.iter().filter_map(|t| s.tasks.get(*t)).filter_map(|t| s.runs.get(&t.run_id)) {
                label = label.join(Label { untrusted: r.untrusted, private: r.private });
                if r.private {
                    from.extend(r.private_from.iter().cloned());
                }
            }
            // A shared project's run and a whisper in a shared project's thread wrote their
            // workspace's words: private to it, whatever their run says.
            if ids.iter().any(|t| s.shared.run_of(t).is_some() || s.shared.whisper_of(t).is_some()) {
                label = label.join(Label::PRIVATE);
                from.insert(String::new());
            }
            (label, from.into_iter().collect())
        })
    }

    /// One of the control tools Magnus calls in a conversation, for the
    /// person the conversation is with: what the tool says back, and whether
    /// it is an error. `turn` is the asking chat turn, recorded on the
    /// control's event (#267, #358).
    pub async fn chat_control(&self, person: &str, tool: &str, input: &Value, turn: &str) -> (String, bool, Option<Value>) {
        let Some(who) = self.person(person) else { return ("no such person".into(), true, None) };
        let id = input["id"].as_str().unwrap_or_default();
        let r: Result<Value, Refused> = match tool {
            "list_tasks" => {
                let limit = input.get("limit").and_then(Value::as_u64).unwrap_or(30).clamp(1, 200) as usize;
                self.as_policy_allows(&who, self.tasks_for(&who, limit).await).await.map(|v| json!({ "tasks": v }))
            }
            "list_schedules" => self.as_policy_allows(&who, self.schedules_for(&who).await).await.map(|v| json!({ "schedules": v })),
            "get_task" => match self.get_task(&who, id).await {
                Ok(row) => self.as_policy_allows(&who, vec![row]).await.map(|mut rows| json!({ "task": rows.pop().unwrap_or(Value::Null) })),
                Err(e) => Err(e),
            },
            "get_schedule" => match self.get_schedule(&who, id).await {
                Ok(row) => self.as_policy_allows(&who, vec![row]).await.map(|mut rows| json!({ "schedule": rows.pop().unwrap_or(Value::Null) })),
                Err(e) => Err(e),
            },
            "cancel_task" => self.cancel_task(&who, id, Some(turn)).await,
            "pause_schedule" => self.pause_schedule(&who, id, Some(turn)).await.map(|_| json!({ "paused": id })),
            "resume_schedule" => self.resume_schedule(&who, id, Some(turn)).await.map(|_| json!({ "resumed": id })),
            "edit_schedule" => self.edit_schedule(&who, id, input, Some(turn)).await,
            "cancel_schedule" => self.cancel_schedule(&who, id, Some(turn)).await,
            _ => Err(Refused::Invalid(format!("{tool} is not a control"))),
        };
        match r {
            Ok(v) => (v.to_string(), false, Some(v)),
            Err(e) => (e.to_string(), true, None),
        }
    }
}

/// The control tools, as the model calls them.
pub const TOOLS: [&str; 9] = ["list_tasks", "list_schedules", "get_task", "get_schedule", "cancel_task", "pause_schedule", "resume_schedule", "edit_schedule", "cancel_schedule"];

/// How a recorded intent reads in a cancel report.
#[derive(Debug, PartialEq)]
enum ReportClass {
    Done,
    Possibly,
    Skip,
}

/// Done when its result says so; possibly done when it is still in
/// flight or its outcome is unknown, whatever the error flag says;
/// skipped when it failed or was never sent (#263).
fn report_class(result: Option<&crate::state::ResultRec>) -> ReportClass {
    match result {
        None => ReportClass::Possibly,
        Some(r) if r.status == "unknown" => ReportClass::Possibly,
        Some(r) if !r.is_error => ReportClass::Done,
        Some(_) => ReportClass::Skip,
    }
}

#[cfg(test)]
mod others_tests;

#[cfg(test)]
mod stop_tests;

#[cfg(test)]
mod tests {
    use super::{controlled_schedule, controlled_task, report_class, sources, Authority, ReportClass};
    use crate::log::Event;
    use crate::state::ResultRec;
    use crate::state::State as Projection;
    use serde_json::{json, Value};

    fn rec(status: &str, is_error: bool) -> ResultRec {
        ResultRec { seq: 0, text: String::new(), is_error, status: status.into(), data: None }
    }

    /// A control's event names the chat run that did it, or the button.
    #[test]
    fn a_controls_event_names_conversation_or_button() {
        assert_eq!(sources(Some("run_1")), (Some("conversation".into()), Some("run_1".into())));
        assert_eq!(sources(None), (Some("button".into()), None));
    }

    /// One task or schedule by id: status, result or latest run, what it
    /// did — the list's row, however old, for its person, the owner and
    /// admins alone (#265).
    #[test]
    fn get_reaches_any_controlled_task_or_schedule() {
        let mut s = Projection::default();
        let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 1, "max_actions": 1, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
        let t0 = chrono::Utc::now();
        let mut seq = 0;
        let mut ev = |at: chrono::DateTime<chrono::Utc>, actor: &str, e: Value| {
            seq += 1;
            s.apply(&Event { seq, at, actor: actor.into(), ev: serde_json::from_value(e).unwrap() });
        };
        for i in 0..31 {
            let at = t0 + chrono::Duration::minutes(i);
            ev(at, "kernel", json!({ "kind": "task_created", "task": format!("t{i:02}"), "run": format!("r{i:02}"), "person": "carol", "text": "Work.", "config": config }));
            ev(at, "kernel", json!({ "kind": "completed", "run": format!("r{i:02}"), "summary": format!("did {i}") }));
        }
        ev(t0, "kernel", json!({ "kind": "task_created", "task": "tb", "run": "rb", "person": "bob", "text": "Work.", "config": config }));
        ev(t0, "kernel", json!({ "kind": "schedule_set", "id": "s1", "person": "carol", "daily_at": "03:00" }));
        ev(t0, "schedule:s1", json!({ "kind": "task_created", "task": "ts", "run": "rs", "person": "carol", "text": "Water.", "config": config }));
        ev(t0, "kernel", json!({ "kind": "completed", "run": "rs", "summary": "watered" }));
        let who = |id: &str, roles: &[&str]| serde_json::from_value::<crate::config::Person>(json!({ "id": id, "roles": roles })).unwrap();
        let (carol, bob, alice) = (who("carol", &[]), who("bob", &[]), who("alice", &["owner"]));
        let of = |p: &crate::config::Person| Authority::of(p, crate::accounts::Role::Member);

        // The oldest of 31, past the list's 30, with its result.
        let oldest = controlled_task(&s, &carol, of(&carol), "t00").expect("the oldest task");
        assert_eq!((&oldest["status"], &oldest["summary"]), (&json!("completed"), &json!("did 0")), "{oldest}");
        assert!(controlled_task(&s, &carol, of(&carol), "t99").is_none(), "no such task");
        assert!(controlled_task(&s, &carol, of(&carol), "tb").is_none(), "another person's task");
        assert!(controlled_task(&s, &bob, of(&bob), "t00").is_none(), "another person's task");
        assert_eq!(controlled_task(&s, &alice, of(&alice), "t00").as_ref().and_then(|r| r["summary"].as_str()), Some("did 0"), "the owner reads anyone's");
        let directory_admin = Authority::of(&bob, crate::accounts::Role::Admin);
        assert!(controlled_task(&s, &bob, directory_admin, "t00").is_some(), "an admin in the server's own directory could not reach carol's task");

        // The schedule with its latest run.
        let got = controlled_schedule(&s, &carol, of(&carol), "s1").expect("the schedule");
        assert_eq!((&got["daily_at"], &got["latest"]["task"], &got["latest"]["summary"]), (&json!("03:00"), &json!("ts"), &json!("watered")), "{got}");
        assert!(controlled_schedule(&s, &carol, of(&carol), "s9").is_none(), "no such schedule");
        assert!(controlled_schedule(&s, &bob, of(&bob), "s1").is_none(), "another person's schedule");
    }

    /// In flight and outcome-unknown read possibly done; done reads
    /// done; failed reads skipped (#263).
    #[test]
    fn cancel_reports_classify_intents_by_outcome() {
        assert_eq!(report_class(None), ReportClass::Possibly);
        assert_eq!(report_class(Some(&rec("unknown", true))), ReportClass::Possibly);
        assert_eq!(report_class(Some(&rec("unknown", false))), ReportClass::Possibly);
        assert_eq!(report_class(Some(&rec("done", false))), ReportClass::Done);
        assert_eq!(report_class(Some(&rec("failed", true))), ReportClass::Skip);
    }

    #[test]
    fn schedule_row_with_latest_matches_schedule_row() {
        let mut s = Projection::default();
        let config = json!({ "adapter": "a", "model": "m", "max_retries": 0, "max_tokens": 1, "budget": { "max_model_calls": 1, "max_actions": 1, "max_usd": 1.0 }, "verifier": false, "instructions": "", "harness": "" });
        let t0 = chrono::Utc::now();
        s.apply(&Event {
            seq: 1,
            at: t0,
            actor: "person:carol".into(),
            ev: serde_json::from_value(json!({ "kind": "schedule_set", "id": "s1", "person": "carol", "daily_at": "03:00" })).unwrap(),
        });
        s.apply(&Event {
            seq: 2,
            at: t0 + chrono::Duration::minutes(1),
            actor: "schedule:s1".into(),
            ev: serde_json::from_value(json!({ "kind": "task_created", "task": "t1", "run": "r1", "person": "carol", "text": "Old", "config": config })).unwrap(),
        });
        s.apply(&Event {
            seq: 3,
            at: t0 + chrono::Duration::minutes(2),
            actor: "schedule:s1".into(),
            ev: serde_json::from_value(json!({ "kind": "task_created", "task": "t2", "run": "r2", "person": "carol", "text": "New", "config": config })).unwrap(),
        });
        let sc = &s.arrangements.schedules()["s1"];
        let direct = super::schedule_row(&s, sc);
        let pre = super::schedule_row_with_latest(&s, sc, s.tasks.get("t2"));
        assert_eq!(direct, pre);
        assert_eq!(pre["latest"]["task"], json!("t2"));
    }
}
