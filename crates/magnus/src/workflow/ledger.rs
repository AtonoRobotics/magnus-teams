//! Event-sourced state projection and person-erasure implementation for workflows.

use super::ir::WorkflowSpec;
use crate::forget::{Erased, Forget};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    Saved {
        id: String,
        person: String,
        version: u32,
        #[serde(default)]
        title: String,
        #[serde(default)]
        spec: Option<WorkflowSpec>,
        source: String,
    },
    Deleted {
        id: String,
        person: String,
    },
    ScheduleBound {
        schedule_id: String,
        person: String,
        workflow_id: String,
        #[serde(default)]
        inputs: Value,
    },
    RunBound {
        run: String,
        person: String,
        workflow_id: String,
        version: u32,
        #[serde(default)]
        spec: Option<WorkflowSpec>,
        #[serde(default)]
        inputs: Value,
    },
    StepStarted {
        run: String,
        step_id: String,
        attempt: u32,
    },
    StepCompleted {
        run: String,
        step_id: String,
        #[serde(default)]
        output: Value,
        skipped: bool,
        duration_ms: u64,
        llm_used: bool,
    },
    StepFailed {
        run: String,
        step_id: String,
        attempt: u32,
        #[serde(default)]
        error: String,
        retryable: bool,
    },
    StepSuspended {
        run: String,
        step_id: String,
        reason: String,
    },
    RunCompleted {
        run: String,
        #[serde(default)]
        output: Value,
    },
    RunFailed {
        run: String,
        #[serde(default)]
        error: String,
    },
}

impl Change {
    pub fn run(&self) -> Option<&str> {
        match self {
            Change::RunBound { run, .. }
            | Change::StepStarted { run, .. }
            | Change::StepCompleted { run, .. }
            | Change::StepFailed { run, .. }
            | Change::StepSuspended { run, .. }
            | Change::RunCompleted { run, .. }
            | Change::RunFailed { run, .. } => Some(run),
            Change::Saved { .. } | Change::Deleted { .. } | Change::ScheduleBound { .. } => None,
        }
    }

    pub fn person(&self) -> Option<&str> {
        match self {
            Change::Saved { person, .. } | Change::Deleted { person, .. } | Change::ScheduleBound { person, .. } | Change::RunBound { person, .. } => Some(person),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SavedWorkflow {
    pub id: String,
    pub person: String,
    pub version: u32,
    pub title: String,
    pub spec: Option<WorkflowSpec>,
    pub source: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ScheduleBinding {
    pub schedule_id: String,
    pub person: String,
    pub workflow_id: String,
    pub inputs: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct StepCheckpoint {
    pub completed: bool,
    pub skipped: bool,
    pub attempts: u32,
    pub output: Value,
    pub duration_ms: u64,
    pub llm_used: bool,
    pub last_error: Option<String>,
    pub suspended_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct WorkflowRunState {
    pub run: String,
    pub person: String,
    pub workflow_id: String,
    pub version: u32,
    pub spec: Option<WorkflowSpec>,
    pub inputs: Value,
    pub steps: BTreeMap<String, StepCheckpoint>,
    pub completed: bool,
    pub failed: Option<String>,
    pub output: Value,
}

#[derive(Clone, Debug, Default)]
pub struct Ledger {
    pub saved: BTreeMap<String, SavedWorkflow>,
    pub runs: HashMap<String, WorkflowRunState>,
    pub schedule_bindings: HashMap<String, ScheduleBinding>,
}

impl Ledger {
    pub fn apply(&mut self, c: &Change, at: DateTime<Utc>) {
        match c {
            Change::Saved { id, person, version, title, spec, source } => {
                self.saved.insert(
                    id.clone(),
                    SavedWorkflow { id: id.clone(), person: person.clone(), version: *version, title: title.clone(), spec: spec.clone(), source: source.clone(), updated_at: at },
                );
            }
            Change::Deleted { id, person } => {
                if self.saved.get(id).is_some_and(|w| w.person == *person) {
                    self.saved.remove(id);
                }
                self.schedule_bindings.retain(|_, b| !(b.person == *person && b.workflow_id == *id));
            }
            Change::ScheduleBound { schedule_id, person, workflow_id, inputs } => {
                self.schedule_bindings.insert(
                    schedule_id.clone(),
                    ScheduleBinding { schedule_id: schedule_id.clone(), person: person.clone(), workflow_id: workflow_id.clone(), inputs: inputs.clone() },
                );
            }
            Change::RunBound { run, person, workflow_id, version, spec, inputs } => {
                self.runs.insert(
                    run.clone(),
                    WorkflowRunState {
                        run: run.clone(),
                        person: person.clone(),
                        workflow_id: workflow_id.clone(),
                        version: *version,
                        spec: spec.clone(),
                        inputs: inputs.clone(),
                        steps: BTreeMap::new(),
                        completed: false,
                        failed: None,
                        output: Value::Null,
                    },
                );
            }
            Change::StepStarted { run, step_id, attempt } => {
                if let Some(st) = self.runs.get_mut(run) {
                    let entry = st.steps.entry(step_id.clone()).or_insert_with(|| StepCheckpoint {
                        completed: false,
                        skipped: false,
                        attempts: 0,
                        output: Value::Null,
                        duration_ms: 0,
                        llm_used: false,
                        last_error: None,
                        suspended_reason: None,
                    });
                    entry.attempts = (*attempt).max(entry.attempts);
                    entry.suspended_reason = None;
                }
            }
            Change::StepCompleted { run, step_id, output, skipped, duration_ms, llm_used } => {
                if let Some(st) = self.runs.get_mut(run) {
                    let entry = st.steps.entry(step_id.clone()).or_insert_with(|| StepCheckpoint {
                        completed: true,
                        skipped: *skipped,
                        attempts: 1,
                        output: output.clone(),
                        duration_ms: *duration_ms,
                        llm_used: *llm_used,
                        last_error: None,
                        suspended_reason: None,
                    });
                    entry.completed = true;
                    entry.skipped = *skipped;
                    entry.output = output.clone();
                    entry.duration_ms = *duration_ms;
                    entry.llm_used = *llm_used;
                    entry.suspended_reason = None;
                    entry.last_error = None;
                }
            }
            Change::StepFailed { run, step_id, attempt, error, .. } => {
                if let Some(st) = self.runs.get_mut(run) {
                    let entry = st.steps.entry(step_id.clone()).or_insert_with(|| StepCheckpoint {
                        completed: false,
                        skipped: false,
                        attempts: *attempt,
                        output: Value::Null,
                        duration_ms: 0,
                        llm_used: false,
                        last_error: Some(error.clone()),
                        suspended_reason: None,
                    });
                    entry.attempts = (*attempt).max(entry.attempts);
                    entry.last_error = Some(error.clone());
                }
            }
            Change::StepSuspended { run, step_id, reason } => {
                if let Some(st) = self.runs.get_mut(run) {
                    let entry = st.steps.entry(step_id.clone()).or_insert_with(|| StepCheckpoint {
                        completed: false,
                        skipped: false,
                        attempts: 1,
                        output: Value::Null,
                        duration_ms: 0,
                        llm_used: false,
                        last_error: None,
                        suspended_reason: Some(reason.clone()),
                    });
                    entry.suspended_reason = Some(reason.clone());
                }
            }
            Change::RunCompleted { run, output } => {
                if let Some(st) = self.runs.get_mut(run) {
                    st.completed = true;
                    st.output = output.clone();
                }
            }
            Change::RunFailed { run, error } => {
                if let Some(st) = self.runs.get_mut(run) {
                    st.failed = Some(error.clone());
                }
            }
        }
    }

    pub fn is_workflow_run(&self, run: &str) -> bool {
        self.runs.contains_key(run)
    }

    pub fn saved_of(&self, person: &str) -> Vec<&SavedWorkflow> {
        self.saved.values().filter(|w| w.person == person).collect()
    }

    pub fn get_saved(&self, person: &str, id: &str) -> Option<&SavedWorkflow> {
        self.saved.get(id).filter(|w| w.person == person)
    }

    pub fn run_of(&self, person: &str, run: &str) -> Option<&WorkflowRunState> {
        self.runs.get(run).filter(|r| r.person == person)
    }

    pub fn schedule_binding(&self, schedule_id: &str) -> Option<&ScheduleBinding> {
        self.schedule_bindings.get(schedule_id)
    }
}

impl Forget for Ledger {
    fn forget(&mut self, who: &Erased) {
        self.saved.retain(|_, w| !who.is(&w.person));
        self.schedule_bindings.retain(|_, b| !who.is(&b.person));
        self.runs.retain(|run_id, r| !who.is(&r.person) && !who.runs.contains(run_id));
    }
}
