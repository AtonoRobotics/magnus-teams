//! Pooled virtual Xvfb displays (`:10..:25`) for unattended background runs and
//! defense-in-depth host sanitization of AT-SPI2 / loopback CDP semantic UI trees.

use super::client::{self, GuestRequest};
#[cfg(test)]
pub(crate) use super::semantic_redact::REDACTED_PLACEHOLDER;
pub(crate) use super::semantic_redact::{cap_text_bytes, redact_secret_text, sanitize_host_semantic_tree, HARD_SEMANTIC_MAX_NODES};
use crate::kernel::Kernel;
use crate::state::State;
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

pub(crate) const FOREGROUND_DISPLAY: &str = ":0";
pub(crate) const FOREGROUND_DISPLAY_NUM: u16 = 0;
const VIRTUAL_DISPLAY_MIN: u16 = 10;
const VIRTUAL_DISPLAY_MAX: u16 = 25;
pub(crate) const DEFAULT_SEMANTIC_MAX_NODES: u32 = 200;
const MAX_SEMANTIC_INPUT_TEXT_BYTES: usize = 4096;
const MAX_NODE_REF_BYTES: usize = 160;
const MAX_KEYS_BYTES: usize = 64;
const MAX_KEY_CHORD_PARTS: usize = 6;
const SEMANTIC_WAIT_SECS: Duration = Duration::from_secs(20);
const DISPLAY_ALLOC_WAIT_SECS: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VirtualLease {
    pub computer_id: String,
    pub display: String,
}

#[derive(Default)]
pub(crate) struct VirtualDisplayPool {
    leases: Mutex<HashMap<String, VirtualLease>>,
}

impl VirtualDisplayPool {
    pub(crate) fn get(&self, run_id: &str) -> Option<VirtualLease> {
        self.leases.lock().unwrap_or_else(|e| e.into_inner()).get(run_id).cloned()
    }

    pub(crate) fn insert(&self, run_id: String, computer_id: String, display: String) {
        self.leases.lock().unwrap_or_else(|e| e.into_inner()).insert(run_id, VirtualLease { computer_id, display });
    }

    pub(crate) fn take(&self, run_id: &str) -> Option<VirtualLease> {
        self.leases.lock().unwrap_or_else(|e| e.into_inner()).remove(run_id)
    }
}

/// Returns true when `run` is unattended background/scheduled work, which runs on
/// a pooled virtual display (`:10..:25`) isolated from interactive `:0` takeover.
pub(crate) fn run_uses_virtual_display(s: &State, run: &str) -> bool {
    crate::run::kind::RunKind::of(s, run).is_background() || crate::run::kind::RunKind::of(s, run).under_schedule()
}

/// Validates a display string (`:0` or `:10..:25`) and returns its numeric id.
pub(crate) fn parse_display(display: &str) -> Result<u16> {
    let trimmed = display.trim();
    let rest = trimmed.strip_prefix(':').ok_or_else(|| anyhow!("invalid display '{display}': must start with ':'"))?;
    anyhow::ensure!(
        !rest.is_empty() && rest.len() <= 2 && rest.bytes().all(|b| b.is_ascii_digit()),
        "invalid display '{display}': expected :0 or :{VIRTUAL_DISPLAY_MIN}..:{VIRTUAL_DISPLAY_MAX}"
    );
    let num: u16 = rest.parse()?;
    anyhow::ensure!(
        num == FOREGROUND_DISPLAY_NUM || (VIRTUAL_DISPLAY_MIN..=VIRTUAL_DISPLAY_MAX).contains(&num),
        "display '{display}' outside allowed range (:0 or :{VIRTUAL_DISPLAY_MIN}..:{VIRTUAL_DISPLAY_MAX})"
    );
    Ok(num)
}

/// Validates a pooled virtual display string (`:10..:25`), refusing `:0`.
pub(crate) fn parse_virtual_display(display: &str) -> Result<u16> {
    let num = parse_display(display)?;
    anyhow::ensure!(num != FOREGROUND_DISPLAY_NUM, "foreground display :0 cannot be managed as a pooled virtual display");
    Ok(num)
}

pub(crate) fn screenshot_path_for(display: &str) -> Result<String> {
    let num = parse_display(display)?;
    if num == FOREGROUND_DISPLAY_NUM {
        Ok("/tmp/magnus-shot.png".to_string())
    } else {
        Ok(format!("/tmp/magnus-shot-{num}.png"))
    }
}

fn validate_node_ref(node_ref: &str) -> Result<String> {
    anyhow::ensure!(!node_ref.is_empty() && node_ref.len() <= MAX_NODE_REF_BYTES, "node_ref length must be 1..={MAX_NODE_REF_BYTES} bytes");
    let body = node_ref.strip_prefix("atspi:").or_else(|| node_ref.strip_prefix("cdp:")).ok_or_else(|| anyhow!("node_ref must begin with 'atspi:' or 'cdp:'"))?;
    anyhow::ensure!(!body.is_empty() && !body.contains(".."), "node_ref body is empty or contains '..'");
    anyhow::ensure!(body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'-' | b'_')), "node_ref contains disallowed characters");
    Ok(node_ref.to_string())
}

fn validate_keys(keys: &str) -> Result<String> {
    anyhow::ensure!(!keys.is_empty() && keys.len() <= MAX_KEYS_BYTES, "keys length must be 1..={MAX_KEYS_BYTES} bytes");
    let parts: Vec<&str> = keys.split('+').collect();
    anyhow::ensure!(!parts.is_empty() && parts.len() <= MAX_KEY_CHORD_PARTS, "keys chord must have 1..={MAX_KEY_CHORD_PARTS} keys");
    for part in parts {
        anyhow::ensure!(!part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'), "keys contains invalid key token");
    }
    Ok(keys.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ValidatedSemanticAct {
    pub action: String,
    pub node_ref: Option<String>,
    pub text: Option<String>,
    pub keys: Option<String>,
}

pub(crate) fn validate_semantic_act_input(input: &Value) -> Result<ValidatedSemanticAct> {
    let action = input["action"].as_str().ok_or_else(|| anyhow!("computer_ui_act requires string 'action'"))?;
    anyhow::ensure!(matches!(action, "click" | "focus" | "set_value" | "select" | "press_key"), "unsupported semantic action '{action}'");

    let node_ref = match input.get("node_ref") {
        Some(Value::String(s)) => Some(validate_node_ref(s)?),
        Some(Value::Null) | None => None,
        Some(_) => bail!("node_ref must be a string"),
    };
    let keys = match input.get("keys") {
        Some(Value::String(s)) => Some(validate_keys(s)?),
        Some(Value::Null) | None => None,
        Some(_) => bail!("keys must be a string"),
    };
    let text = match input.get("text") {
        Some(Value::String(s)) => {
            anyhow::ensure!(s.len() <= MAX_SEMANTIC_INPUT_TEXT_BYTES && !s.as_bytes().contains(&0), "text must be <= {MAX_SEMANTIC_INPUT_TEXT_BYTES} bytes without NUL");
            Some(s.clone())
        }
        Some(Value::Null) | None => None,
        Some(_) => bail!("text must be a string"),
    };

    match action {
        "click" | "focus" if node_ref.is_none() => bail!("{action} requires node_ref"),
        "set_value" | "select" if node_ref.is_none() || text.is_none() => {
            bail!("{action} requires node_ref and text")
        }
        "press_key" if keys.is_none() => bail!("press_key requires keys"),
        _ => {}
    }

    Ok(ValidatedSemanticAct { action: action.to_string(), node_ref, text, keys })
}

impl Kernel {
    /// Allocates or reuses a pooled virtual Xvfb display (`:10..:25`) for a background run.
    pub(crate) async fn ensure_virtual_display(&self, socket: &Path, computer_id: &str, run_id: &str) -> Result<String> {
        if let Some(existing) = self.virtual_displays.get(run_id) {
            if existing.computer_id == computer_id {
                return Ok(existing.display);
            }
        }
        let reply = client::guest_for(socket, computer_id, GuestRequest::DisplayAlloc { run_id: run_id.to_string() }, DISPLAY_ALLOC_WAIT_SECS).await?;
        if reply.get("ok").and_then(Value::as_bool) != Some(true) {
            let reason = reply.get("error").and_then(Value::as_str).unwrap_or("display allocation failed");
            bail!("{}", redact_secret_text(reason));
        }
        let raw_display = reply.get("display").and_then(Value::as_str).ok_or_else(|| anyhow!("guest display_alloc reply missing display"))?;
        let num = parse_virtual_display(raw_display)?;
        let display = format!(":{num}");
        self.virtual_displays.insert(run_id.to_string(), computer_id.to_string(), display.clone());
        Ok(display)
    }

    /// Best-effort release of any pooled virtual display leased by `run_id`.
    pub(crate) async fn release_virtual_display(&self, run_id: &str) {
        let Some(lease) = self.virtual_displays.take(run_id) else {
            return;
        };
        let Ok(socket) = self.computer_socket() else {
            return;
        };
        if let Err(e) = client::guest_for(&socket, &lease.computer_id, GuestRequest::DisplayRelease { display: lease.display.clone() }, DISPLAY_ALLOC_WAIT_SECS).await {
            tracing::warn!(
                run = %run_id,
                display = %lease.display,
                "release virtual display failed: {e:#}"
            );
        }
    }
}

pub(super) async fn semantic_tree_on(socket: &Path, id: &str, display: &str, max_nodes: Option<u32>) -> Result<Value> {
    let num = parse_display(display)?;
    let canonical = format!(":{num}");
    let cap = max_nodes.unwrap_or(DEFAULT_SEMANTIC_MAX_NODES).clamp(1, HARD_SEMANTIC_MAX_NODES);
    let reply = client::guest_for(socket, id, GuestRequest::SemanticTree { display: canonical, max_nodes: Some(cap) }, SEMANTIC_WAIT_SECS).await?;
    if reply.get("ok").and_then(Value::as_bool) == Some(false) {
        let reason = reply.get("error").and_then(Value::as_str).unwrap_or("semantic tree unavailable");
        bail!("{}", cap_text_bytes(&redact_secret_text(reason)));
    }
    Ok(sanitize_host_semantic_tree(reply, cap))
}

pub(super) async fn semantic_act_on(socket: &Path, id: &str, display: &str, input: &Value) -> Result<Value> {
    let num = parse_display(display)?;
    let canonical = format!(":{num}");
    let ValidatedSemanticAct { action, node_ref, text, keys } = validate_semantic_act_input(input)?;
    let mut reply = client::guest_for(socket, id, GuestRequest::SemanticAct { display: canonical, action, node_ref, text, keys }, SEMANTIC_WAIT_SECS).await?;
    if reply.get("ok").and_then(Value::as_bool) == Some(false) {
        let reason = reply.get("error").and_then(Value::as_str).unwrap_or("semantic action failed");
        bail!("{}", cap_text_bytes(&redact_secret_text(reason)));
    }
    if let Some(obj) = reply.as_object_mut() {
        if let Some(msg) = obj.get("message").and_then(Value::as_str).map(ToOwned::to_owned) {
            obj.insert("message".into(), Value::String(cap_text_bytes(&redact_secret_text(&msg))));
        }
        obj.insert("host_sanitized".into(), Value::Bool(true));
    }
    Ok(reply)
}
