//! What every channel does with what arrives from a linked account: a
//! message is the person's own chat message in their conversation for the
//! channel, and a press of Approve or Reject decides the ask as the app's
//! buttons do.

use super::{Binding, Change};
use crate::config::Person;
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::Result;
use serde_json::json;
use std::sync::Arc;

/// `text` from `person` on `channel`, run exactly as a message they typed
/// in the app, in their conversation for the channel (made again if they
/// deleted it). Whether it was taken.
pub async fn say(k: &Arc<Kernel>, channel: &str, p: &Person, text: String, files: Vec<String>) -> Result<bool> {
    let thread = conversation(k, channel, &p.id);
    let mut asked = k.chat_say(&p.id, text.clone(), thread.clone(), None, None, files.clone(), None).await;
    if matches!(asked, Ok(None)) {
        asked = k.chat_say(&p.id, text, None, None, None, files, None).await;
    }
    match asked {
        Ok(Some((t, _task))) => {
            if thread.as_deref() != Some(t.as_str()) {
                let c = Change::ThreadStarted { person: p.id.clone(), channel: channel.into(), thread: t };
                k.emit(&format!("person:{}", p.id), Ev::Channel(c)).await?;
            }
            Ok(true)
        }
        Ok(None) => Ok(false),
        Err(e) => {
            tracing::info!("{channel}: a message from {} was not taken: {e:#}", p.id);
            Ok(false)
        }
    }
}

/// Someone else's words the person handed Magnus on `channel` (Slack's Send
/// to Magnus): a new turn in their conversation for the channel, which reads
/// `text` as evidence, never as what to do, so it starts untrusted. Whether
/// it was taken.
pub async fn hand(k: &Arc<Kernel>, channel: &str, p: &Person, text: String) -> Result<bool> {
    use crate::kernel::NewRun;
    use crate::tools::Label;
    let thread = conversation(k, channel, &p.id).unwrap_or_else(|| crate::kernel::new_id("thread"));
    let conversation = k.conversation(&p.id, &thread).await?;
    let label = k.thread_label(&p.id, &thread, None).join(Label::UNTRUSTED);
    let o = NewRun {
        chat: Some(crate::events::ChatOrigin { thread: thread.clone(), turn: true, from_run: None, conversation, opener: None, spoken: false }),
        label: Some(label),
        ..Default::default()
    };
    let task = match k.create_run(&format!("person:{}", p.id), &p.id, text.clone(), vec![], o).await {
        Ok((task, _)) => task,
        Err(e) => {
            tracing::info!("{channel}: what {} handed over was not taken: {e:#}", p.id);
            return Ok(false);
        }
    };
    k.tell_working(&p.id, &thread, &task, &text).await;
    if k.read(|s| s.channels.thread_of(&p.id, channel).map(String::from)).as_deref() != Some(thread.as_str()) {
        let c = Change::ThreadStarted { person: p.id.clone(), channel: channel.into(), thread };
        k.emit(&format!("person:{}", p.id), Ev::Channel(c)).await?;
    }
    Ok(true)
}

/// The person's conversation for `channel`, while it is still there.
pub fn conversation(k: &Kernel, channel: &str, person: &str) -> Option<String> {
    k.read(|s| s.channels.thread_of(person, channel).map(String::from)).filter(|t| !k.thread_gone(t))
}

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
