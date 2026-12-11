//! Strictly opt-in takeover-to-routine UI action recorder.
//!
//! Captures nothing unless the computer's owning user holds takeover and starts a
//! recording session. Passwords, OTP codes, and secret tokens are redacted at
//! capture time and compiled into human-in-the-loop `Gate` steps.

use super::ir::{
    is_valid_slug, known_tools_for, validate_spec, CompiledPlan, OnError, RetryPolicy, StepKind, WorkflowSpec, MAX_RECORDED_ACTIONS, RECORDING_IDLE_TIMEOUT_SECS,
    WORKFLOW_SCHEMA_VERSION,
};
use crate::computer::semantic_redact::{contains_secret_otp_digits, is_sensitive_input, redact_secret_text, REDACTED_PLACEHOLDER};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const RECORDING_IDLE_TIMEOUT: Duration = Duration::from_secs(RECORDING_IDLE_TIMEOUT_SECS);
const MAX_STEP_SLUG_CHARS: usize = 32;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedInputStep {
    pub action: String,
    #[serde(default)]
    pub target_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(default)]
    pub is_password: bool,
}

#[derive(Clone, Debug)]
struct StoredStep {
    action: String,
    target_id: Option<String>,
    role: Option<String>,
    label: String,
    value: Option<String>,
    x: Option<i32>,
    y: Option<i32>,
    keys: Option<String>,
    sensitive: bool,
}

struct RecordingSession {
    person: String,
    title: String,
    actions: Vec<StoredStep>,
    last_activity: Instant,
}

#[derive(Default)]
pub struct Recorder {
    sessions: Mutex<HashMap<String, RecordingSession>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CompiledRecording {
    pub spec: WorkflowSpec,
    pub step_count: usize,
    pub execution_order: Vec<String>,
    pub redacted_fields: usize,
}

fn sanitize_label(raw: Option<&str>, fallback: &str) -> String {
    let trimmed = raw.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(fallback);
    let cleaned = redact_secret_text(trimmed);
    cleaned.chars().take(64).collect()
}

fn step_slug(prefix: &str, idx: usize) -> String {
    let base: String = prefix.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).take(MAX_STEP_SLUG_CHARS).collect();
    let trimmed = base.trim_matches('_');
    let head = if trimmed.is_empty() || trimmed.as_bytes()[0].is_ascii_digit() { "step" } else { trimmed };
    let candidate = format!("{head}_{}", idx + 1);
    if is_valid_slug(&candidate) {
        candidate
    } else {
        format!("step_{}", idx + 1)
    }
}

fn same_target(a: &StoredStep, b: &StoredStep) -> bool {
    match (&a.target_id, &b.target_id) {
        (Some(ta), Some(tb)) if !ta.is_empty() && ta == tb => true,
        _ => !a.label.is_empty() && a.label == b.label && a.role == b.role,
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self, computer_id: &str) -> bool {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, s| s.last_activity.elapsed() <= RECORDING_IDLE_TIMEOUT);
        guard.contains_key(computer_id)
    }

    pub fn abort_computer(&self, computer_id: &str) {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(computer_id);
    }

    pub fn start(&self, computer_id: &str, person: &str, title: String) -> Result<(), String> {
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, s| s.last_activity.elapsed() <= RECORDING_IDLE_TIMEOUT);
        if let Some(existing) = guard.get(computer_id) {
            return Err(format!("recording is already active for {}", existing.person));
        }
        guard.insert(
            computer_id.to_string(),
            RecordingSession {
                person: person.to_string(),
                title: if title.trim().is_empty() { "Recorded desktop routine".into() } else { title.trim().to_string() },
                actions: Vec::new(),
                last_activity: Instant::now(),
            },
        );
        Ok(())
    }

    pub fn record_step(&self, computer_id: &str, person: &str, step: RecordedInputStep) -> Result<(usize, bool), String> {
        let action = step.action.trim().to_ascii_lowercase();
        if action.is_empty() {
            return Err("recorded action cannot be empty".into());
        }
        let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, s| s.last_activity.elapsed() <= RECORDING_IDLE_TIMEOUT);
        let Some(sess) = guard.get_mut(computer_id) else {
            return Err("no active workflow recording for this computer".into());
        };
        if sess.person != person {
            return Err("only the user who started this recording may append steps".into());
        }
        sess.last_activity = Instant::now();

        if action == "focus" {
            return Ok((sess.actions.len(), false));
        }

        let sensitive_meta = is_sensitive_input(step.role.as_deref(), step.label.as_deref(), step.is_password)
            || step.target_id.as_deref().is_some_and(|t| is_sensitive_input(step.role.as_deref(), Some(t), false));
        let value_has_secret = step.value.as_deref().is_some_and(|v| contains_secret_otp_digits(v) || redact_secret_text(v) != v);
        let keys_have_secret = step.keys.as_deref().is_some_and(|k| contains_secret_otp_digits(k) || redact_secret_text(k) != k);
        let sensitive = sensitive_meta || value_has_secret || keys_have_secret;

        let safe_label = sanitize_label(step.label.as_deref().or(step.target_id.as_deref()), "target element");
        let safe_target = step.target_id.as_deref().map(redact_secret_text).filter(|s| !s.is_empty());
        let stored = StoredStep {
            action: action.clone(),
            target_id: safe_target,
            role: step.role.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()),
            label: safe_label,
            value: if sensitive { None } else { step.value.map(|v| redact_secret_text(&v)) },
            x: step.x,
            y: step.y,
            keys: if sensitive { None } else { step.keys.map(|k| redact_secret_text(&k)) },
            sensitive,
        };

        let is_text_edit = matches!(action.as_str(), "set_value" | "type");
        if is_text_edit {
            if let Some(last) = sess.actions.last_mut() {
                if matches!(last.action.as_str(), "set_value" | "type") && same_target(last, &stored) {
                    last.sensitive |= stored.sensitive;
                    last.value = if last.sensitive { None } else { stored.value };
                    return Ok((sess.actions.len(), sensitive));
                }
            }
        }
        if sess.actions.len() >= MAX_RECORDED_ACTIONS {
            return Err(format!("recorded workflow cannot exceed {MAX_RECORDED_ACTIONS} actions"));
        }
        sess.actions.push(stored);
        Ok((sess.actions.len(), sensitive))
    }

    pub fn stop_and_compile(&self, computer_id: &str, person: &str, name: Option<String>, description: Option<String>) -> Result<CompiledRecording, String> {
        let sess = {
            let mut guard = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            guard.retain(|_, s| s.last_activity.elapsed() <= RECORDING_IDLE_TIMEOUT);
            let Some(existing) = guard.get(computer_id) else {
                return Err("no active workflow recording for this computer".into());
            };
            if existing.person != person {
                return Err("only the user who started this recording may stop it".into());
            }
            guard.remove(computer_id).ok_or_else(|| "recording vanished".to_string())?
        };
        if sess.actions.is_empty() {
            return Err("recording contains no actions".into());
        }

        let mut steps = Vec::with_capacity(sess.actions.len() + 1);
        let mut prev_id: Option<String> = None;
        let mut redacted_fields = 0usize;

        for (idx, act) in sess.actions.iter().enumerate() {
            let id = step_slug(&act.action, idx);
            let depends_on = prev_id.iter().cloned().collect::<Vec<_>>();
            let kind = if act.sensitive {
                redacted_fields += 1;
                StepKind::Gate {
                    message: format!("Sensitive input redacted ({}): complete field {} during review before continuing.", REDACTED_PLACEHOLDER, act.label),
                    require_approval: true,
                    condition: None,
                }
            } else if let Some(tid) = &act.target_id {
                let mut payload = json!({
                    "action": if act.action == "type" { "set_value" } else { &act.action },
                    "target_id": tid,
                });
                if let Some(v) = &act.value {
                    payload["value"] = json!(v);
                }
                StepKind::Tool { tool: "computer_ui_act".into(), input: payload, alternatives: vec![] }
            } else if act.action == "key" || act.keys.is_some() {
                StepKind::Tool { tool: "computer_key".into(), input: json!({ "keys": act.keys.as_deref().unwrap_or("Return") }), alternatives: vec![] }
            } else if matches!(act.action.as_str(), "type" | "set_value") {
                StepKind::Tool { tool: "computer_type".into(), input: json!({ "text": act.value.as_deref().unwrap_or("") }), alternatives: vec![] }
            } else {
                StepKind::Tool { tool: "computer_click".into(), input: json!({ "x": act.x.unwrap_or(0), "y": act.y.unwrap_or(0) }), alternatives: vec![] }
            };
            steps.push(super::ir::WorkflowStep { id: id.clone(), depends_on, when: None, retry: RetryPolicy::default(), on_error: OnError::Fail, kind });
            prev_id = Some(id);
        }

        let wf_name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or(sess.title);
        let desc = description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(|| format!("Recorded UI workflow '{wf_name}'"));

        let complete_id = step_slug("complete", steps.len());
        steps.push(super::ir::WorkflowStep {
            id: complete_id,
            depends_on: prev_id.into_iter().collect(),
            when: None,
            retry: RetryPolicy::default(),
            on_error: OnError::Fail,
            kind: StepKind::Complete { summary: format!("Completed recorded workflow '{wf_name}'"), deliverable: None },
        });

        let spec = WorkflowSpec { schema_version: WORKFLOW_SCHEMA_VERSION, name: wf_name, description: desc, inputs: vec![], steps, output: None };
        let plan: CompiledPlan = validate_spec(&spec, Some(&known_tools_for(None)))?;
        Ok(CompiledRecording { spec, step_count: plan.execution_order.len(), execution_order: plan.execution_order, redacted_fields })
    }
}
