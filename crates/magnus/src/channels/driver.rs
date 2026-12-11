//! Unified channel driver abstraction, shared identity binding helpers, and
//! channel registry metadata (`ChannelDriver`).

use super::routes::ChannelView;
use super::{slack, telegram, Account, Binding, Change, Outbound};
use crate::events::Ev;
use crate::kernel::Kernel;
use anyhow::Result;
use chrono::Utc;
use std::sync::Arc;

/// Capabilities declared by a channel driver so intake, delivery, and the UI
/// understand what each transport natively supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelCapabilities {
    pub interactive_approvals: bool,
    pub threads: bool,
    pub attachments: bool,
    pub voice_notes: bool,
    pub direct_link: bool,
}

/// Static metadata advertised by a `ChannelDriver`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    pub capabilities: ChannelCapabilities,
}

/// Unified channel transport interface building on `Outbound`.
#[async_trait::async_trait]
pub trait ChannelDriver: Outbound + Send + Sync {
    fn descriptor(&self) -> ChannelDescriptor;
}

/// Human-readable display title for any known channel ID.
pub fn title(channel: &str) -> &'static str {
    match channel {
        telegram::CHANNEL => "Telegram",
        slack::CHANNEL => "Slack",
        super::email_cc::CHANNEL => "Email",
        super::msteams::CHANNEL => "Microsoft Teams",
        super::whatsapp::CHANNEL => "WhatsApp",
        _ => "Channel",
    }
}

/// Channel status rows for `GET /v1/channels`.
/// `telegram` and `slack` remain at indices 0 and 1 for backwards
/// compatibility; Stage 7 drivers appear once configured or linked.
pub fn views(k: &Kernel, person: &str) -> Vec<ChannelView> {
    let tg_binding = k.read(|s| s.channels.binding_of(person, telegram::CHANNEL).cloned());
    let tg_account = tg_binding.as_ref().map(|b| b.name.as_ref().map_or_else(|| b.account.clone(), |n| format!("@{n}")));
    let tg = ChannelView {
        id: telegram::CHANNEL,
        configured: telegram::settings(k).is_some(),
        available: telegram::available(k),
        linked: tg_binding.is_some(),
        account: tg_account,
        report: None,
    };

    let on_slack = k.read(|s| s.channels.binding_of(person, slack::CHANNEL).is_some());
    let sl = ChannelView {
        id: slack::CHANNEL,
        configured: slack::settings(k).is_some(),
        available: slack::available(k),
        linked: on_slack,
        account: slack::linking::shown(k, person),
        report: slack::report::report_of(k, person).map(|(_, r)| format!("#{}", r.name)),
    };

    let mut out = vec![tg, sl];
    for extra in [super::email_cc::view(k, person), super::msteams::view(k, person), super::whatsapp::view(k, person)] {
        if extra.configured || extra.linked {
            out.push(extra);
        }
    }
    out
}

/// Resolve the unique active person matching `email` case-insensitively.
/// Returns `None` if zero or multiple people share the email (fail-closed).
pub(crate) fn by_email(k: &Kernel, email: &str) -> Option<String> {
    let needle = email.trim();
    if needle.is_empty() {
        return None;
    }
    let found: Vec<String> =
        k.accounts.local_people().into_iter().filter(|(_, p)| p.email.as_deref().is_some_and(|e| e.trim().eq_ignore_ascii_case(needle))).map(|(id, _)| id).collect();
    match found.as_slice() {
        [one] if k.person(one).is_some() => Some(one.clone()),
        _ => None,
    }
}

/// Bind external account `a` on `channel` to `person`.
/// Refuses hijacking an account currently bound to a different person;
/// replaces `person`'s own previous account on that channel atomically.
pub(crate) async fn bind_account(k: &Arc<Kernel>, channel: &str, person: &str, a: Account) -> Result<Option<Binding>> {
    if k.read(|s| s.channels.bound(channel, &a.account).is_some_and(|b| b.person != person)) {
        return Ok(None);
    }
    let actor = format!("person:{person}");
    let now = Utc::now();
    let mut evs = vec![];
    if let Some(old) = k.read(|s| s.channels.binding_of(person, channel).cloned()).filter(|old| old.account != a.account) {
        evs.push((actor.as_str(), Ev::Channel(Change::Unlinked { person: person.into(), channel: channel.into(), account: old.account, by: "replaced".into(), at: now })));
    }
    let linked = Change::Linked { person: person.into(), channel: channel.into(), account: a.account.clone(), chat: a.chat, name: a.name, at: now };
    evs.push((actor.as_str(), Ev::Channel(linked)));
    k.emit_all(evs).await?;
    Ok(k.read(|s| s.channels.bound(channel, &a.account).cloned()))
}

/// Unlink `person` from `channel`, if currently bound.
pub(crate) async fn unlink_account(k: &Arc<Kernel>, channel: &str, person: &str, by: &str) -> Result<()> {
    if let Some(b) = k.read(|s| s.channels.binding_of(person, channel).cloned()) {
        let c = Change::Unlinked { person: person.into(), channel: channel.into(), account: b.account, by: by.into(), at: Utc::now() };
        k.emit(&format!("person:{person}"), Ev::Channel(c)).await?;
    }
    Ok(())
}

/// Validate a channel endpoint URL: `https://` everywhere, or loopback `http://` for local tests/relays.
pub(crate) fn check_https_or_local(section: &str, field: &str, raw: &str) -> Result<()> {
    let u = url::Url::parse(raw).map_err(|e| anyhow::anyhow!("[{section}] {field} {raw:?} is not a URL: {e}"))?;
    let local = u.scheme() == "http" && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    anyhow::ensure!(u.scheme() == "https" || local, "[{section}] {field} {raw:?} must use https:// (plain http only for loopback)");
    Ok(())
}

/// Outbound privacy/credential check shared across channel @mentions and CC threads.
pub(crate) async fn release_gate(k: &Arc<Kernel>, run: &crate::state::Run, task: &str, summary: &str) -> crate::shared::post_check::Gate {
    if run.status != crate::state::Status::Completed {
        crate::shared::post_check::Gate::Hold { why: "it could not finish, so nothing was posted; ask again".into(), scrub_flagged: false }
    } else {
        k.release_answer(run, task, summary, vec![]).await
    }
}
