//! What every channel does with a press of Approve or Reject from a linked
//! account: it decides the ask as the app's buttons do. (A message is the
//! intake's: `channels::intake`.)

use super::{Binding, Change};
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::Result;
use serde_json::json;
use std::sync::Arc;

/// Decide `item` as `b`'s person, through the app's own path, and record
/// that it was decided on `channel`. What the presser is told.
pub async fn decide(k: &Arc<Kernel>, channel: &str, b: &Binding, item: &str, decision: &str) -> Result<String> {
    let Some(p) = k.person(&b.person) else { return Ok("This account is not linked to Magnus.".into()) };
    let answer = k.respond(&p, item, &json!({ "decision": decision, "scope": "once" })).await;
    Ok(match answer {
        Ok(crate::inbox::Answer::Ok | crate::inbox::Answer::Started(_)) => {
            let answered = Change::Answered { person: p.id.clone(), channel: channel.into(), item: item.into(), decision: decision.into() };
            k.emit(&format!("person:{}", p.id), Ev::Channel(answered)).await?;
            if decision == "approve" { "Approved." } else { "Rejected." }.into()
        }
        Ok(crate::inbox::Answer::Conflict(m) | crate::inbox::Answer::Forbidden(m)) => m.to_string(),
        Ok(crate::inbox::Answer::NotFound) => "This ask is gone.".into(),
        Ok(crate::inbox::Answer::Invalid(_)) => "Decide this one in the app.".into(),
        Err(e) => {
            tracing::warn!("{channel}: an answer to {item} was not recorded: {e:#}");
            "Magnus could not record that. Try again in the app.".into()
        }
    })
}

/// Whether the press on `message` in `chat` may decide `item` for `b`: the
/// ask is theirs and that message is the one it was sent as.
pub fn may_decide(k: &Kernel, channel: &str, b: &Binding, item: &str, here: Option<(&str, &str)>) -> Option<super::SentAsk> {
    let sent = k.read(|s| s.channels.ask(channel, item).cloned())?;
    let mine = k.read(|s| s.inbox.items().get(item).is_some_and(|i| i.person == b.person));
    (mine && sent.person == b.person && here.is_none_or(|(c, m)| c == sent.chat && m == sent.message)).then_some(sent)
}
