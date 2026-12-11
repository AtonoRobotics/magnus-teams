use crate::display_pool::{cdp_port_for_display, parse_display};
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const DEFAULT_MAX_NODES: u32 = 200;
pub const HARD_MAX_NODES: u32 = 500;
pub const MAX_TEXT_BYTES: usize = 256;
pub const MAX_INPUT_TEXT_BYTES: usize = 4096;
pub const MAX_NODE_REF_BYTES: usize = 160;
pub const MAX_KEYS_BYTES: usize = 64;
pub const SEMANTIC_TIMEOUT_SECONDS: u64 = 15;
pub const SEMANTIC_HELPER_PATH: &str = "/usr/local/lib/magnus/desktop/semantic.py";
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

const SEMANTIC_TIMEOUT: Duration = Duration::from_secs(SEMANTIC_TIMEOUT_SECONDS);
const HELPER_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_HELPER_STDOUT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_HELPER_STDERR_BYTES: u64 = 64 * 1024;

const MAX_KEY_CHORD_PARTS: usize = 6;
const SENSITIVE_ROLE_KEYWORDS: &[&str] = &["password-text", "password text", "password"];
const SENSITIVE_LABEL_KEYWORDS: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "otp",
    "one-time code",
    "one time code",
    "2fa",
    "mfa",
    "totp",
    "verification code",
    "security code",
    "cvv",
    "cvc",
    "ssn",
    "social security",
    "api key",
    "apikey",
    "api_key",
    "access token",
    "refresh token",
    "auth token",
    "client secret",
    "private key",
    "recovery key",
    "seed phrase",
    "secret key",
];
const SECRET_KEY_ASSIGN_PREFIXES: &[&str] = &[
    "authorization",
    "access_token",
    "refresh_token",
    "auth_token",
    "client_secret",
    "private_key",
    "secret_key",
    "api_key",
    "apikey",
    "passphrase",
    "passcode",
    "password",
    "passwd",
    "secret",
    "token",
    "otp",
    "cvv",
];
const TOKEN_PREFIXES: &[&str] = &[
    "sk-proj-",
    "sk-ant-",
    "sk-live-",
    "sk_test_",
    "sk-",
    "AIza",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxr-",
    "xoxs-",
    "AKIA",
    "ASIA",
    "glpat-",
    "npm_",
    "pypi-",
];
const MIN_SECRET_TOKEN_LEN: usize = 12;

pub fn validate_action(action: &str) -> Result<&str, String> {
    match action {
        "click" | "focus" | "set_value" | "select" | "press_key" => Ok(action),
        _ => Err(format!("unsupported semantic action '{action}': expected click, focus, set_value, select, or press_key")),
    }
}

pub fn validate_node_ref(node_ref: &str) -> Result<&str, String> {
    if node_ref.is_empty() || node_ref.len() > MAX_NODE_REF_BYTES {
        return Err(format!("node_ref length must be 1..={MAX_NODE_REF_BYTES} bytes"));
    }
    let body = node_ref.strip_prefix("atspi:").or_else(|| node_ref.strip_prefix("cdp:")).ok_or_else(|| "node_ref must begin with 'atspi:' or 'cdp:'".to_string())?;
    if body.is_empty() || body.contains("..") {
        return Err("node_ref body is empty or contains '..'".into());
    }
    if !body.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'-' | b'_')) {
        return Err("node_ref contains disallowed characters".into());
    }
    Ok(node_ref)
}

pub fn validate_keys(keys: &str) -> Result<&str, String> {
    if keys.is_empty() || keys.len() > MAX_KEYS_BYTES {
        return Err(format!("keys length must be 1..={MAX_KEYS_BYTES} bytes"));
    }
    let parts: Vec<&str> = keys.split('+').collect();
    if parts.is_empty() || parts.len() > MAX_KEY_CHORD_PARTS {
        return Err(format!("keys chord must have 1..={MAX_KEY_CHORD_PARTS} keys"));
    }
    for part in parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("keys contains invalid key name".into());
        }
    }
    Ok(keys)
}

pub fn validate_act_request(display: &str, action: &str, node_ref: Option<&str>, text: Option<&str>, keys: Option<&str>) -> Result<(u16, u16), String> {
    let display_num = parse_display(display)?;
    let cdp_port = cdp_port_for_display(display_num)?;
    let action = validate_action(action)?;
    if let Some(nr) = node_ref {
        validate_node_ref(nr)?;
    }
    if let Some(k) = keys {
        validate_keys(k)?;
    }
    if let Some(t) = text {
        if t.len() > MAX_INPUT_TEXT_BYTES || t.as_bytes().contains(&0) {
            return Err(format!("input text must be <= {MAX_INPUT_TEXT_BYTES} bytes without NUL"));
        }
    }
    match action {
        "click" | "focus" if node_ref.is_none() => return Err(format!("{action} requires node_ref")),
        "set_value" | "select" if node_ref.is_none() || text.is_none() => {
            return Err(format!("{action} requires node_ref and text"));
        }
        "press_key" if keys.is_none() => return Err("press_key requires keys".into()),
        _ => {}
    }
    Ok((display_num, cdp_port))
}

pub fn cap_text_bytes(input: &str) -> String {
    if input.len() <= MAX_TEXT_BYTES {
        return input.to_string();
    }
    let ellipsis = "…";
    let budget = MAX_TEXT_BYTES.saturating_sub(ellipsis.len());
    let mut end = budget.min(input.len());
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + ellipsis.len());
    out.push_str(&input[..end]);
    out.push_str(ellipsis);
    out
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b'+' | b'=')
}

fn is_url_val_byte(b: u8) -> bool {
    !b.is_ascii_whitespace() && !matches!(b, b'&' | b'#' | b'"' | b'\'')
}

fn scan_jwt(slice: &str) -> Option<usize> {
    if !slice.starts_with("eyJ") {
        return None;
    }
    let bytes = slice.as_bytes();
    let mut i = 0usize;
    let mut dots = 0usize;
    let mut seg_len = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'.' {
            if seg_len < 6 {
                return None;
            }
            dots += 1;
            seg_len = 0;
        } else if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=') {
            seg_len += 1;
        } else {
            break;
        }
        i += 1;
    }
    if dots == 2 && seg_len >= 6 && i >= 24 {
        Some(i)
    } else {
        None
    }
}

fn scan_bearer(slice: &str) -> Option<usize> {
    const BEARER: &str = "bearer ";
    if slice.len() <= BEARER.len() {
        return None;
    }
    if !slice.get(..BEARER.len())?.eq_ignore_ascii_case(BEARER) {
        return None;
    }
    let bytes = slice.as_bytes();
    let mut i = BEARER.len();
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && is_token_byte(bytes[i]) {
        i += 1;
    }
    if i - start >= 8 {
        Some(i)
    } else {
        None
    }
}

fn scan_key_assign(slice: &str, prev_is_ident: bool) -> Option<(usize, usize)> {
    if prev_is_ident {
        return None;
    }
    let bytes = slice.as_bytes();
    for &key in SECRET_KEY_ASSIGN_PREFIXES {
        if slice.len() <= key.len() {
            continue;
        }
        let Some(head) = slice.get(..key.len()) else {
            continue;
        };
        if !head.eq_ignore_ascii_case(key) {
            continue;
        }
        let mut i = key.len();
        // Allow closing quote right after key name (e.g. "api_key": "...")
        let mut quoted_key = false;
        if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
            quoted_key = true;
            i += 1;
        }
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i >= bytes.len() || !matches!(bytes[i], b'=' | b':') {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        let mut value_quote = None;
        if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
            value_quote = Some(bytes[i]);
            i += 1;
        } else if quoted_key {
            // Unquoted JSON/object non-string values like null/false won't trigger unless non-empty below
        }
        let val_start = i;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = value_quote {
                if b == q {
                    break;
                }
            } else if !is_url_val_byte(b) || matches!(b, b',' | b';' | b')' | b']' | b'}') {
                break;
            }
            i += 1;
        }
        if i > val_start {
            let val_slice = &slice[val_start..i];
            if val_slice.eq_ignore_ascii_case("null") || val_slice.eq_ignore_ascii_case("false") || val_slice.eq_ignore_ascii_case("true") {
                continue;
            }
            return Some((val_start, i));
        }
    }
    None
}

/// Redacts secret tokens, private keys, bearer headers, and credential key-value assignments.
pub fn redact_secret_text(input: &str) -> String {
    if let Some(idx) = input.find("-----BEGIN ") {
        if input[idx..].contains("PRIVATE KEY-----") {
            let mut out = String::from(&input[..idx]);
            out.push_str(REDACTED_PLACEHOLDER);
            return out;
        }
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &input[i..];
        let prev_ident = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if let Some(len) = scan_jwt(rest) {
            out.push_str(REDACTED_PLACEHOLDER);
            i += len;
            continue;
        }
        if !prev_ident {
            if let Some(len) = scan_bearer(rest) {
                out.push_str("Bearer ");
                out.push_str(REDACTED_PLACEHOLDER);
                i += len;
                continue;
            }
            let mut matched_prefix = None;
            for &prefix in TOKEN_PREFIXES {
                if rest.starts_with(prefix) {
                    let mut end = prefix.len();
                    while end < bytes.len() - i && is_token_byte(bytes[i + end]) {
                        end += 1;
                    }
                    if end >= prefix.len() + MIN_SECRET_TOKEN_LEN || (matches!(prefix, "AKIA" | "ASIA") && end >= 16) {
                        matched_prefix = Some(end);
                        break;
                    }
                }
            }
            if let Some(end) = matched_prefix {
                out.push_str(REDACTED_PLACEHOLDER);
                i += end;
                continue;
            }
        }
        if let Some((val_start, val_end)) = scan_key_assign(rest, prev_ident) {
            out.push_str(&rest[..val_start]);
            out.push_str(REDACTED_PLACEHOLDER);
            i += val_end;
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn contains_any_keyword(text: &str, keywords: &[&str]) -> bool {
    let lower = text.to_ascii_lowercase();
    keywords.iter().any(|kw| {
        let Some(pos) = lower.find(kw) else {
            return false;
        };
        // Avoid false positives on words like "spin" matching "pin"
        let before_ok = pos == 0 || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after_idx = pos + kw.len();
        let after_ok = after_idx == lower.len() || !lower.as_bytes()[after_idx].is_ascii_alphanumeric();
        before_ok && after_ok
    })
}

fn contains_secret_otp_digits(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if !(lower.contains("otp")
        || lower.contains("verification code")
        || lower.contains("one-time")
        || lower.contains("security code")
        || lower.contains("2fa")
        || lower.contains("passcode"))
    {
        return false;
    }
    text.split(|c: char| !c.is_ascii_digit()).any(|run| (4..=8).contains(&run.len()))
}

fn node_is_sensitive(node: &Map<String, Value>) -> bool {
    if node.get("is_password").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    if node.get("input_type").and_then(Value::as_str) == Some("password") {
        return true;
    }
    if let Some(role) = node.get("role").and_then(Value::as_str) {
        let lower_role = role.to_ascii_lowercase();
        if SENSITIVE_ROLE_KEYWORDS.iter().any(|kw| lower_role.contains(kw)) {
            return true;
        }
    }
    let is_input_role = node
        .get("role")
        .and_then(Value::as_str)
        .map(|r| {
            let lr = r.to_ascii_lowercase();
            lr.contains("text") || lr.contains("entry") || lr.contains("input") || lr.contains("edit") || lr.contains("password")
        })
        .unwrap_or(false);
    for key in ["name", "label", "placeholder", "description"] {
        if let Some(s) = node.get(key).and_then(Value::as_str) {
            if contains_any_keyword(s, SENSITIVE_LABEL_KEYWORDS)
                || contains_any_keyword(s, &["pin code", "pin number", "enter pin", "security pin"])
                || (is_input_role && contains_any_keyword(s, &["pin"]))
            {
                return true;
            }
        }
    }
    false
}

fn sanitize_string_field(map: &mut Map<String, Value>, key: &str, force_redact: bool) -> bool {
    let Some(val) = map.get(key).and_then(Value::as_str).map(ToOwned::to_owned) else {
        return false;
    };
    if val.is_empty() {
        return false;
    }
    let next = if force_redact || contains_secret_otp_digits(&val) { REDACTED_PLACEHOLDER.to_string() } else { cap_text_bytes(&redact_secret_text(&val)) };
    let changed = next != val;
    map.insert(key.to_string(), Value::String(next));
    changed
}

/// Sanitizes and bounds the semantic UI tree returned by the guest helper.
pub fn redact_and_cap_tree(mut payload: Value, max_nodes: u32) -> Value {
    let cap = max_nodes.clamp(1, HARD_MAX_NODES) as usize;
    let Some(root) = payload.as_object_mut() else {
        return json!({ "ok": false, "error": "malformed semantic tree payload" });
    };
    let mut any_redacted = false;
    let mut truncated = false;
    let mut total_nodes = None;
    if let Some(Value::Array(nodes)) = root.get_mut("nodes") {
        let total = nodes.len();
        total_nodes = Some(total);
        if total > cap {
            nodes.truncate(cap);
            truncated = true;
        }
        for node_val in nodes.iter_mut() {
            let Some(node) = node_val.as_object_mut() else {
                continue;
            };
            let sensitive = node_is_sensitive(node);
            let raw_value = node.get("value").and_then(Value::as_str).map(ToOwned::to_owned).unwrap_or_default();
            let raw_name = node.get("name").and_then(Value::as_str).map(ToOwned::to_owned).unwrap_or_default();

            let r1 = sanitize_string_field(node, "value", sensitive);
            let r2 = sanitize_string_field(node, "text", sensitive);
            // If AT-SPI mirrored the secret value directly into `name` on a sensitive input, redact `name` too.
            let mirror_name = sensitive && !raw_value.is_empty() && raw_name == raw_value;
            let r3 = sanitize_string_field(node, "name", mirror_name);
            let r4 = sanitize_string_field(node, "label", false);
            let r5 = sanitize_string_field(node, "description", sensitive);
            let r6 = sanitize_string_field(node, "placeholder", false);
            let r7 = sanitize_string_field(node, "url", false);
            if sensitive || r1 || r2 || r3 || r4 || r5 || r6 || r7 {
                if sensitive || node.get("value").and_then(Value::as_str) == Some(REDACTED_PLACEHOLDER) {
                    node.insert("redacted".into(), Value::Bool(true));
                }
                if r1 || r2 || r3 || r4 || r5 || r6 || r7 {
                    any_redacted = true;
                }
            }
        }
    }
    if truncated {
        root.insert("truncated".into(), Value::Bool(true));
    }
    if let Some(total) = total_nodes {
        root.insert("total_nodes".into(), json!(total));
    }
    if let Some(title) = root.get("title").and_then(Value::as_str).map(ToOwned::to_owned) {
        let scrubbed = cap_text_bytes(&redact_secret_text(&title));
        if scrubbed != title {
            any_redacted = true;
        }
        root.insert("title".into(), Value::String(scrubbed));
    }
    root.insert("redacted_fields_present".into(), Value::Bool(any_redacted));
    payload
}

pub fn tree(display: &str, max_nodes: Option<u32>) -> Value {
    let display_num = match parse_display(display) {
        Ok(n) => n,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    let cdp_port = match cdp_port_for_display(display_num) {
        Ok(p) => p,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    let limit = max_nodes.unwrap_or(DEFAULT_MAX_NODES).clamp(1, HARD_MAX_NODES);
    let req = json!({
        "op": "tree",
        "display": format!(":{display_num}"),
        "cdp_port": cdp_port,
        "max_nodes": limit,
    });
    match run_helper(&req) {
        Ok(raw) => redact_and_cap_tree(raw, limit),
        Err(err) => json!({ "ok": false, "error": err }),
    }
}

pub fn act(display: &str, action: &str, node_ref: Option<&str>, text: Option<&str>, keys: Option<&str>) -> Value {
    let (display_num, cdp_port) = match validate_act_request(display, action, node_ref, text, keys) {
        Ok(pair) => pair,
        Err(err) => return json!({ "ok": false, "error": err }),
    };
    let req = json!({
        "op": "act",
        "display": format!(":{display_num}"),
        "cdp_port": cdp_port,
        "action": action,
        "node_ref": node_ref,
        "text": text,
        "keys": keys,
    });
    match run_helper(&req) {
        Ok(mut raw) => {
            if let Some(obj) = raw.as_object_mut() {
                if let Some(msg) = obj.get("message").and_then(Value::as_str).map(ToOwned::to_owned) {
                    obj.insert("message".into(), Value::String(cap_text_bytes(&redact_secret_text(&msg))));
                }
            }
            raw
        }
        Err(err) => json!({ "ok": false, "error": err }),
    }
}

fn spawn_bounded_reader<R: Read + Send + 'static>(reader: Option<R>, limit: u64) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(r) = reader {
            let _ = r.take(limit).read_to_end(&mut buf);
        }
        buf
    })
}

fn run_helper(req: &Value) -> Result<Value, String> {
    let mut child = Command::new("python3")
        .args(["-I", SEMANTIC_HELPER_PATH])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn semantic helper: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let payload = serde_json::to_vec(req).map_err(|e| format!("encode helper request: {e}"))?;
        stdin.write_all(&payload).map_err(|e| format!("write helper request: {e}"))?;
    }

    let stdout_reader = spawn_bounded_reader(child.stdout.take(), MAX_HELPER_STDOUT_BYTES);
    let stderr_reader = spawn_bounded_reader(child.stderr.take(), MAX_HELPER_STDERR_BYTES);

    let deadline = Instant::now() + SEMANTIC_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(format!("semantic helper timed out after {SEMANTIC_TIMEOUT_SECONDS}s"));
                }
                std::thread::sleep(HELPER_POLL_INTERVAL);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("wait semantic helper: {e}"));
            }
        }
    };

    let stdout_bytes = stdout_reader.join().unwrap_or_default();
    let stderr_bytes = stderr_reader.join().unwrap_or_default();
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
        let stdout = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
        if let Ok(val) = serde_json::from_str::<Value>(&stdout) {
            if val.get("ok").and_then(Value::as_bool) == Some(false) {
                return Ok(val);
            }
        }
        let detail = if stderr.is_empty() { stdout } else { stderr };
        return Err(format!("semantic helper exited with {status}: {detail}"));
    }
    serde_json::from_slice(&stdout_bytes).map_err(|e| format!("decode semantic helper output: {e}"))
}

#[cfg(test)]
#[path = "semantic_tests.rs"]
mod tests;
