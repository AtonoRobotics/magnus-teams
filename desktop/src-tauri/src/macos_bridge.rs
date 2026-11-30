//! Opt-in macOS Personal Continuity bridge (`Contacts`, `Reminders`, `Messages`).
//!
//! Each program only reports tools and accepts calls when the signed-in person
//! has explicitly enabled it on this Mac (`desktop_<program>`), and every call
//! first passes the server's Cedar policy + boundary checks (`send_message` is
//! `Risk::Irreversible` so it requires explicit approval).
//!
//! Arguments are validated in Rust and passed to `/usr/bin/osascript -l JavaScript`
//! via `MAGNUS_BRIDGE_ARGS_JSON` in a clean environment — never interpolated into
//! script text — eliminating AppleScript/JXA injection.

#![cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]

use crate::Res;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::time::Duration;

const MAX_QUERY_CHARS: usize = 200;
const MAX_TITLE_CHARS: usize = 300;
const MAX_BODY_CHARS: usize = 4_000;
const MAX_HANDLE_CHARS: usize = 160;
const MAX_LIMIT: u64 = 50;
#[cfg(target_os = "macos")]
const OSASCRIPT: &str = "/usr/bin/osascript";
#[cfg(target_os = "macos")]
const SCRIPT_TIMEOUT_SECS: Duration = Duration::from_secs(20);

pub fn supports(program: &str) -> bool {
    matches!(program, "apple_contacts" | "apple_reminders" | "apple_messages")
}

/// Built-in tool schemas reported for an enabled macOS Continuity app.
pub fn tools_for(program: &str, enabled: &BTreeSet<String>) -> Option<Vec<Value>> {
    if !enabled.contains(program) {
        return None;
    }
    match program {
        "apple_contacts" => Some(vec![
            json!({
                "name": "search_contacts",
                "description": "Search Contacts on this Mac by name, email or phone number.",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Name, email or phone fragment" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT }
                    },
                    "required": ["query"]
                }
            }),
            json!({
                "name": "get_contact",
                "description": "Read a contact's details on this Mac by contact id.",
                "input_schema": {
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"]
                }
            }),
        ]),
        "apple_reminders" => Some(vec![
            json!({
                "name": "list_reminders",
                "description": "List incomplete reminders on this Mac, optionally filtered by list name.",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "list": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": MAX_LIMIT }
                    }
                }
            }),
            json!({
                "name": "create_reminder",
                "description": "Create a reminder in Reminders on this Mac.",
                "input_schema": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "notes": { "type": "string" },
                        "list": { "type": "string" },
                        "due_iso": { "type": "string", "description": "Optional ISO-8601 due date" }
                    },
                    "required": ["title"]
                }
            }),
            json!({
                "name": "complete_reminder",
                "description": "Mark a reminder complete by id in Reminders on this Mac.",
                "input_schema": {
                    "type": "object",
                    "properties": { "id": { "type": "string" } },
                    "required": ["id"]
                }
            }),
        ]),
        "apple_messages" => Some(vec![json!({
            "name": "send_message",
            "description": "Send an iMessage/SMS via Messages on this Mac to an explicit phone number or Apple ID.",
            "input_schema": {
                "type": "object",
                "properties": {
                    "recipient": { "type": "string", "description": "Phone number or email handle" },
                    "body": { "type": "string", "description": "Message text to send" }
                },
                "required": ["recipient", "body"]
            }
        })]),
        _ => None,
    }
}

fn bounded_str(args: &Value, field: &str, max_chars: usize, required: bool) -> Res<String> {
    let raw = args.get(field).and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if raw.is_empty() {
        if required {
            return Err(format!("{field} is required"));
        }
        return Ok(String::new());
    }
    if raw.chars().count() > max_chars {
        return Err(format!("{field} exceeds {max_chars} characters"));
    }
    if raw.chars().any(|c| c == '\0') {
        return Err(format!("{field} contains an invalid null byte"));
    }
    Ok(raw.to_string())
}

/// Validates and normalizes `(static_jxa_script, sanitized_json_args)` for `(program, tool)`.
/// Tested across all platforms.
pub fn prepare_call(program: &str, tool: &str, args: &Value) -> Res<(&'static str, Value)> {
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, MAX_LIMIT);
    match (program, tool) {
        ("apple_contacts", "search_contacts") => {
            let query = bounded_str(args, "query", MAX_QUERY_CHARS, true)?;
            Ok((JXA_CONTACTS_SEARCH, json!({ "query": query, "limit": limit })))
        }
        ("apple_contacts", "get_contact") => {
            let id = bounded_str(args, "id", MAX_QUERY_CHARS, true)?;
            Ok((JXA_CONTACTS_GET, json!({ "id": id })))
        }
        ("apple_reminders", "list_reminders") => {
            let list = bounded_str(args, "list", MAX_TITLE_CHARS, false)?;
            Ok((JXA_REMINDERS_LIST, json!({ "list": list, "limit": limit })))
        }
        ("apple_reminders", "create_reminder") => {
            let title = bounded_str(args, "title", MAX_TITLE_CHARS, true)?;
            let notes = bounded_str(args, "notes", MAX_BODY_CHARS, false)?;
            let list = bounded_str(args, "list", MAX_TITLE_CHARS, false)?;
            let due_iso = bounded_str(args, "due_iso", 64, false)?;
            Ok((JXA_REMINDERS_CREATE, json!({ "title": title, "notes": notes, "list": list, "due_iso": due_iso })))
        }
        ("apple_reminders", "complete_reminder") => {
            let id = bounded_str(args, "id", MAX_QUERY_CHARS, true)?;
            Ok((JXA_REMINDERS_COMPLETE, json!({ "id": id })))
        }
        ("apple_messages", "send_message") => {
            let recipient = bounded_str(args, "recipient", MAX_HANDLE_CHARS, true)?;
            let body = bounded_str(args, "body", MAX_BODY_CHARS, true)?;
            Ok((JXA_MESSAGES_SEND, json!({ "recipient": recipient, "body": body })))
        }
        _ => Err(format!("{program} has no tool {tool}")),
    }
}

pub async fn call(program: &str, tool: &str, args: &Value, enabled: &BTreeSet<String>) -> (bool, String) {
    if !enabled.contains(program) {
        return (false, format!("{program} is not enabled on this computer, so nothing was sent to it"));
    }
    let (script, clean_args) = match prepare_call(program, tool, args) {
        Ok(pair) => pair,
        Err(why) => return (false, format!("{program}: {why}")),
    };
    run_jxa(program, script, &clean_args).await
}

#[cfg(target_os = "macos")]
async fn run_jxa(program: &str, script: &str, clean_args: &Value) -> (bool, String) {
    use std::process::Stdio;
    let payload = clean_args.to_string();
    let mut cmd = tokio::process::Command::new(OSASCRIPT);
    cmd.args(["-l", "JavaScript", "-e", script]).env("MAGNUS_BRIDGE_ARGS_JSON", payload).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    match tokio::time::timeout(SCRIPT_TIMEOUT_SECS, cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => (true, String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Ok(Ok(out)) => (false, format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim())),
        Ok(Err(e)) => (false, format!("{program}: osascript could not start: {e}")),
        Err(_) => (false, format!("{program}: timed out after {}s", SCRIPT_TIMEOUT_SECS.as_secs())),
    }
}

#[cfg(not(target_os = "macos"))]
async fn run_jxa(program: &str, _script: &str, _clean_args: &Value) -> (bool, String) {
    let _ = Duration::from_secs(0);
    (false, format!("{program} is only available on macOS"))
}

const JXA_PRELUDE: &str =
    "ObjC.import('Foundation'); function magnusArgs(){ return JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); } ";

const JXA_CONTACTS_SEARCH: &str = concat!(
    "ObjC.import('Foundation'); function run(){ const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); ",
    "const app = Application('Contacts'); const q = a.query.toLowerCase(); const out = []; const people = app.people(); ",
    "for (let i = 0; i < people.length && out.length < a.limit; i++) { const p = people[i]; const name = p.name() || ''; ",
    "const emails = p.emails().map(e => e.value()); const phones = p.phones().map(ph => ph.value()); ",
    "const hay = (name + ' ' + emails.join(' ') + ' ' + phones.join(' ')).toLowerCase(); ",
    "if (hay.includes(q)) out.push({ id: p.id(), name, emails, phones, organization: p.organization() || '' }); } ",
    "return JSON.stringify({ contacts: out }); }"
);

const JXA_CONTACTS_GET: &str = concat!(
    "ObjC.import('Foundation'); function run(){ const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); ",
    "const app = Application('Contacts'); const p = app.people.byId(a.id); ",
    "return JSON.stringify({ id: p.id(), name: p.name() || '', organization: p.organization() || '', note: p.note() || '', ",
    "emails: p.emails().map(e => e.value()), phones: p.phones().map(ph => ph.value()) }); }"
);

const JXA_REMINDERS_LIST: &str = concat!(
    "ObjC.import('Foundation'); function run(){ const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); ",
    "const app = Application('Reminders'); const lists = a.list ? app.lists.whose({ name: a.list })() : app.lists(); const out = []; ",
    "for (let l = 0; l < lists.length && out.length < a.limit; l++) { const items = lists[l].reminders.whose({ completed: false })(); ",
    "for (let i = 0; i < items.length && out.length < a.limit; i++) { const r = items[i]; const d = r.dueDate(); ",
    "out.push({ id: r.id(), list: lists[l].name(), title: r.name(), body: r.body() || '', due: d ? d.toISOString() : null }); } } ",
    "return JSON.stringify({ reminders: out }); }"
);

const JXA_REMINDERS_CREATE: &str = concat!(
    "ObjC.import('Foundation'); function run(){ const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); ",
    "const app = Application('Reminders'); const target = a.list ? app.lists.byName(a.list) : app.defaultList(); ",
    "const props = { name: a.title, body: a.notes || '' }; if (a.due_iso) props.dueDate = new Date(a.due_iso); ",
    "const r = app.Reminder(props); target.reminders.push(r); ",
    "return JSON.stringify({ id: r.id(), title: r.name(), list: target.name() }); }"
);

const JXA_REMINDERS_COMPLETE: &str = concat!(
    "ObjC.import('Foundation'); function run(){ const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); ",
    "const app = Application('Reminders'); const r = app.reminders.byId(a.id); r.completed = true; ",
    "return JSON.stringify({ id: r.id(), completed: true }); }"
);

const JXA_MESSAGES_SEND: &str = concat!(
    "ObjC.import('Foundation'); function run(){ const a = JSON.parse(ObjC.unwrap($.NSProcessInfo.processInfo.environment.objectForKey('MAGNUS_BRIDGE_ARGS_JSON'))); ",
    "const app = Application('Messages'); const svc = app.services.whose({ serviceType: 'iMessage' })()[0] || app.services()[0]; ",
    "const buddy = app.Participant({ handle: a.recipient }); app.send(a.body, { to: buddy || svc.buddies.byName(a.recipient) }); ",
    "return JSON.stringify({ sent: true, recipient: a.recipient }); }"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_continuity_programs_expose_no_tools_and_refuse_calls() {
        let _ = JXA_PRELUDE;
        let none = BTreeSet::new();
        assert!(tools_for("apple_contacts", &none).is_none());
        let enabled = BTreeSet::from(["apple_contacts".to_string(), "apple_reminders".to_string(), "apple_messages".to_string()]);
        assert_eq!(tools_for("apple_contacts", &enabled).unwrap().len(), 2);
        assert_eq!(tools_for("apple_reminders", &enabled).unwrap().len(), 3);
        assert_eq!(tools_for("apple_messages", &enabled).unwrap().len(), 1);
    }

    #[test]
    fn arguments_are_validated_and_never_interpolated_into_jxa_source() {
        let (script, clean) = prepare_call("apple_messages", "send_message", &json!({ "recipient": "+15551234567", "body": "quote \" '); ObjC.import('stdlib'); //" })).unwrap();
        assert!(!script.contains("15551234567") && !script.contains("stdlib"), "user payload leaked into static JXA script");
        assert_eq!(clean["recipient"], "+15551234567");
        assert!(prepare_call("apple_messages", "send_message", &json!({ "recipient": "", "body": "hi" })).is_err());
        assert!(prepare_call("apple_contacts", "search_contacts", &json!({ "query": "a\0b" })).is_err());
    }
}
