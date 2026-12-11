//! Host defense-in-depth redaction and truncation of semantic UI trees received
//! from a computer VM guest. Even though the guest redacts passwords, OTPs, and
//! API tokens at collection time, host code treats all guest IPC output as untrusted.

use serde_json::{json, Map, Value};

pub(crate) const HARD_SEMANTIC_MAX_NODES: u32 = 500;
const MAX_SEMANTIC_TEXT_BYTES: usize = 256;
const MIN_SECRET_TOKEN_LEN: usize = 12;
pub(crate) const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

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

pub(crate) fn cap_text_bytes(input: &str) -> String {
    if input.len() <= MAX_SEMANTIC_TEXT_BYTES {
        return input.to_string();
    }
    let ellipsis = "…";
    let budget = MAX_SEMANTIC_TEXT_BYTES.saturating_sub(ellipsis.len());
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
    (dots == 2 && seg_len >= 6 && i >= 24).then_some(i)
}

fn scan_bearer(slice: &str) -> Option<usize> {
    const BEARER: &str = "bearer ";
    if slice.len() <= BEARER.len() || !slice.get(..BEARER.len())?.eq_ignore_ascii_case(BEARER) {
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
    (i - start >= 8).then_some(i)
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
        if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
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

pub(crate) fn redact_secret_text(input: &str) -> String {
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
        let before_ok = pos == 0 || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after_idx = pos + kw.len();
        let after_ok = after_idx == lower.len() || !lower.as_bytes()[after_idx].is_ascii_alphanumeric();
        before_ok && after_ok
    })
}

pub(crate) fn contains_secret_otp_digits(text: &str) -> bool {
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

pub(crate) fn is_sensitive_input(role: Option<&str>, label: Option<&str>, is_password: bool) -> bool {
    if is_password {
        return true;
    }
    if let Some(r) = role {
        let lower_role = r.to_ascii_lowercase();
        if SENSITIVE_ROLE_KEYWORDS.iter().any(|kw| lower_role.contains(kw)) {
            return true;
        }
    }
    let is_input_role = role
        .map(|r| {
            let lr = r.to_ascii_lowercase();
            lr.contains("text") || lr.contains("entry") || lr.contains("input") || lr.contains("edit") || lr.contains("password")
        })
        .unwrap_or(false);
    if let Some(s) = label {
        if contains_any_keyword(s, SENSITIVE_LABEL_KEYWORDS)
            || contains_any_keyword(s, &["pin code", "pin number", "enter pin", "security pin"])
            || (is_input_role && contains_any_keyword(s, &["pin"]))
        {
            return true;
        }
    }
    false
}

fn node_is_sensitive(node: &Map<String, Value>) -> bool {
    let is_pwd = node.get("is_password").and_then(Value::as_bool) == Some(true) || node.get("input_type").and_then(Value::as_str) == Some("password");
    let role = node.get("role").and_then(Value::as_str);
    if is_sensitive_input(role, None, is_pwd) {
        return true;
    }
    for key in ["name", "label", "placeholder", "description"] {
        if let Some(s) = node.get(key).and_then(Value::as_str) {
            if is_sensitive_input(role, Some(s), false) {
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

/// Host defense-in-depth redaction and truncation of untrusted guest semantic UI trees.
pub(crate) fn sanitize_host_semantic_tree(mut payload: Value, max_nodes: u32) -> Value {
    let cap = max_nodes.clamp(1, HARD_SEMANTIC_MAX_NODES) as usize;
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
    let already_flagged = root.get("redacted_fields_present").and_then(Value::as_bool).unwrap_or(false);
    root.insert("redacted_fields_present".into(), Value::Bool(already_flagged || any_redacted));
    root.insert("host_sanitized".into(), Value::Bool(true));
    payload
}
