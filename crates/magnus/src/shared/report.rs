//! `shared_report`: lets a person's own run or scheduled routine post a
//! report into a shared project channel they belong to, as `<Member>'s Magnus`.
//!
//! Registered under `Family::ReportChannel` (`Risk::Irreversible`,
//! `Audience::Internal`), every call passes the boundary gate first: a run
//! that read untrusted outside content while holding private data waits on an
//! approval card in the routine author's Inbox (Invariant 4), and otherwise
//! passes the outgoing classifier and Auto Review. At dispatch, `scrub_check`
//! and channel membership (`Role >= Member`, `has_channel`) hold at the final
//! step so raw credentials or unauthorized channels are never written.

use super::routes::{has_channel, new_id};
use super::{Change, Message, Role};
use crate::boundary::Action;
use crate::compartment::query_gate::scrub_check;
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::tools::obj;
use anyhow::{anyhow, Result};
use chrono::Utc;
use magnus_adapter_proto::ToolSpec;
use serde_json::{json, Value};

/// Builtin tool name for posting a report into a shared project channel.
pub const TOOL: &str = "shared_report";
/// Maximum length of a single shared report, in characters.
const MAX_SHARED_REPORT_CHARS: usize = 12_000;

struct ReportTarget {
    ws_id: String,
    ws_name: String,
    channels: Vec<(String, String)>,
}

/// Canonical spec for `Family::specs` (`every_builtin_has_a_spec_in_its_family`).
pub fn default_spec() -> ToolSpec {
    spec_for_targets(&[])
}

fn spec_for_targets(targets: &[ReportTarget]) -> ToolSpec {
    let listing = if targets.is_empty() {
        String::new()
    } else {
        let formatted: Vec<String> = targets
            .iter()
            .map(|t| {
                let cs: Vec<String> = t.channels.iter().map(|(cid, cname)| format!("{cname} ({cid})")).collect();
                format!("\"{}\" (workspace \"{}\": {})", t.ws_name, t.ws_id, cs.join(", "))
            })
            .collect();
        format!(" Open shared projects: {}.", formatted.join("; "))
    };
    ToolSpec {
        name: TOOL.into(),
        description: format!(
            "Post a concise report into a shared project channel you belong to, where every collaborator in that channel reads it as your Magnus.{listing} Use only when the person's instructions or routine ask to post a report there, and include only scrubbed project-safe findings—never raw credentials, private mail, or unrelated personal records."
        ),
        input_schema: obj(
            json!({
                "workspace": { "type": "string", "description": "Workspace id (or exact shared project name)." },
                "channel": { "type": "string", "description": "Optional channel id or channel name (defaults to general)." },
                "thread": { "type": "string", "description": "Optional root message id to post inside an existing thread." },
                "text": { "type": "string", "description": "The report text to post." }
            }),
            &["workspace", "text"],
        ),
    }
}

impl Kernel {
    /// Offers `shared_report` whenever `person` is a collaborator (`Role >= Member`)
    /// in at least one shared project with a visible channel.
    pub(crate) fn shared_report_specs(&self, person: &str) -> Vec<ToolSpec> {
        let targets: Vec<ReportTarget> = self.read(|s| {
            s.shared
                .of(person)
                .into_iter()
                .filter(|w| w.members.get(person).copied().unwrap_or(Role::Guest) > Role::Guest)
                .filter_map(|w| {
                    let channels: Vec<(String, String)> =
                        w.channels.iter().filter(|(cid, _)| w.sees(cid, person) && !w.chat.direct.contains_key(*cid)).map(|(cid, c)| (cid.clone(), c.name.clone())).collect();
                    (!channels.is_empty()).then(|| ReportTarget { ws_id: w.id.clone(), ws_name: w.name.clone(), channels })
                })
                .collect()
        });
        if targets.is_empty() {
            vec![]
        } else {
            vec![spec_for_targets(&targets)]
        }
    }

    /// Execute `shared_report` after boundary admission.
    pub(crate) async fn shared_report_tool(&self, a: &Action) -> Result<(String, bool, Option<Value>)> {
        let person = self.read(|s| s.runs.get(&a.run).map(|r| r.person.clone())).ok_or_else(|| anyhow!("unknown run {}", a.run))?;
        let raw_ws = a.input["workspace"].as_str().unwrap_or_default().trim();
        if raw_ws.is_empty() {
            return Err(anyhow!("workspace is required"));
        }
        let raw_chan = a.input["channel"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let thread = a.input["thread"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let text = a.input["text"].as_str().unwrap_or_default().trim();
        if text.is_empty() || text.chars().count() > MAX_SHARED_REPORT_CHARS {
            return Err(anyhow!("report text must be between 1 and {MAX_SHARED_REPORT_CHARS} characters"));
        }
        if let Some(why) = scrub_check(text) {
            return Err(anyhow!("nothing was posted: the scrubber flagged the report ({why})"));
        }

        let resolved = self.read(|s| {
            let w = s.shared.workspace(raw_ws).or_else(|| s.shared.of(&person).into_iter().find(|w| w.name.eq_ignore_ascii_case(raw_ws)))?;
            let role = w.members.get(&person).copied()?;
            if role <= Role::Guest {
                return None;
            }
            let (cid, cname) = match raw_chan {
                Some(wanted) => w
                    .channels
                    .iter()
                    .find(|(id, c)| w.sees(id, &person) && (*id == wanted || c.name.eq_ignore_ascii_case(wanted.trim_start_matches('#'))))
                    .map(|(id, c)| (id.clone(), c.name.clone()))?,
                None => w
                    .channels
                    .iter()
                    .find(|(id, c)| w.sees(id, &person) && !w.chat.direct.contains_key(*id) && c.name == super::routes::FIRST_CHANNEL)
                    .or_else(|| w.channels.iter().find(|(id, _)| w.sees(id, &person) && !w.chat.direct.contains_key(*id)))
                    .map(|(id, c)| (id.clone(), c.name.clone()))?,
            };
            Some((w.id.clone(), w.name.clone(), cid, cname))
        });

        let Some((ws_id, ws_name, channel_id, channel_name)) = resolved else {
            return Err(anyhow!("no shared project channel matching {raw_ws:?} is open to {person} as a collaborator"));
        };
        if !has_channel(self, &ws_id, &channel_id, &person) {
            return Err(anyhow!("{person} cannot post to #{channel_name} in {ws_name}"));
        }

        let msg_id = new_id();
        let message = Message { id: msg_id.clone(), sender: crate::agent_id::of(&person), text: text.to_string(), thread, at: Utc::now() };
        self.emit(&format!("person:{person}"), Ev::Shared(Change::Message { workspace: ws_id.clone(), channel: channel_id.clone(), message })).await?;

        Ok((
            format!("Posted the report to #{channel_name} in {ws_name}."),
            false,
            Some(json!({ "workspace": ws_id, "channel": channel_id, "channel_name": channel_name, "message_id": msg_id })),
        ))
    }
}
