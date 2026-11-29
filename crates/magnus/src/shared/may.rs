//! What a member may do with a channel's entry, decided once from what they
//! see (`MemberView`) and their role: the app draws its message controls from
//! it (`may` on each entry), and each shared message route refuses what it
//! does not allow. The personal chat's entries carry the same `May`
//! (decisions/2026-11-13-one-message-actions.md).
//!
//! The shared project's own rules, kept here because a shared project needs them:
//! - an answer holding data only its requester may see is neither shared nor
//!   saved for the shared project;
//! - a guest saves nothing, makes no task, pins nothing and has the agent
//!   do nothing;
//! - only who asked asks again, or gives feedback on the answer;
//! - who wrote a message edits it; who wrote it, or whom the agent wrote for,
//!   deletes it, and so does the shared project's owner outside a direct
//!   conversation (the owner, 2026-11-29: "Project owner is the one who
//!   shares it. No admin.").
use super::items::{self, SharedItem};
use super::member_view::{MemberView, Runs, Said};
use super::Role;
use crate::api_error::ApiResult;
use crate::chat_entry::May;
use crate::kernel::Kernel;
use axum::http::StatusCode;

type At = chrono::DateTime<chrono::Utc>;

/// What this member may do with this entry; nothing for a deleted message's
/// place or for the agent's work.
pub fn may<R: Runs>(v: &MemberView<R>, channel: &str, e: &SharedItem) -> Option<May> {
    if !matches!(e.kind, "message" | "answer") {
        return None;
    }
    let me = v.person();
    let w = v.workspace();
    let role = w.members.get(me).copied().unwrap_or(Role::Guest);
    let guest = role == Role::Guest;
    let moderates = role == Role::Owner && !w.chat.direct.contains_key(channel);
    let agent = e.sender.as_deref().is_some_and(crate::agent_id::is_agent);
    let mine = e.sender.as_deref() == Some(me);
    let for_me = agent && e.requester.as_deref() == Some(me);
    let asked = for_me && e.task.is_some();
    let private = e.private == Some(true);
    Some(May {
        edit: mine && !agent,
        retry: asked && !guest,
        feedback: asked,
        share: !private,
        save: !guest && !private,
        task: !guest,
        pin: !guest,
        delete: (mine && !agent) || for_me || moderates,
    })
}

/// The entry `id` if this member sees it and `allowed` lets them act on it:
/// a 404 that does not say whether it exists, or a 403 saying `why`. The
/// channel as a conversation decides both (`crate::conversation`).
pub(super) fn check(k: &Kernel, ws: &str, channel: &str, id: &str, person: &str, allowed: impl Fn(&May) -> bool, why: &str) -> ApiResult<SharedItem> {
    use crate::conversation::{channel as conv, Conversation};
    conv::read(k, ws, person, channel, &conv::Names::new(), |c| c.act(id, allowed, why))
}

/// One entry as this member sees it, with what they may do with it.
pub fn entry<R: Runs>(v: &MemberView<R>, channel: &str, id: &str, now: At) -> Option<SharedItem> {
    let mut e = match v.message(channel, id, now)? {
        Said::Message(m) => items::message(v.workspace(), m),
        Said::Answer(a) => items::answer(&a),
    };
    e.may = may(v, channel, &e);
    Some(e)
}

/// What a member asks to do in a workspace, beside acting on an entry: the
/// shared project's rules for each, decided here once.
pub enum Act<'a> {
    /// Post a message, `with_agent` when it asks the agent or whispers to it,
    /// or start a conversation with the agent: a guest reads and chats, and
    /// has the agent do nothing.
    Post { with_agent: bool },
    /// Take `person` out of the workspace: anyone leaves, its owner removes.
    Remove { person: &'a str },
    /// Delete a file `by` added: they may, and so may its owner.
    DeleteFile { by: &'a str },
    /// Tie a channel to a project its `owner` keeps, or untie it (None):
    /// that project's owner or the shared project's owner ties, the shared
    /// project's owner unties.
    LinkChannel { owner: Option<&'a str> },
}

/// Whether a member with `role`, `me`, may do `a`: why not when not.
pub fn act(role: Role, me: &str, a: Act) -> Result<(), &'static str> {
    let owns = role == Role::Owner;
    let (ok, why) = match a {
        Act::Post { with_agent } => (!with_agent || role > Role::Guest, "a guest can read and chat, and cannot have the agent act"),
        Act::Remove { person } => (person == me || owns, "only the shared project's owner removes someone else"),
        Act::DeleteFile { by } => (by == me || owns, "only who added it, or the shared project's owner, may delete it"),
        Act::LinkChannel { owner: Some(owner) } => (owner == me || owns, "that project's owner or the shared project's owner ties a channel to it"),
        Act::LinkChannel { owner: None } => (owns, "the shared project's owner unties a channel"),
    };
    if ok {
        Ok(())
    } else {
        Err(why)
    }
}

/// `act`, as a route refuses: a 403 saying why not.
pub fn allow(role: Role, me: &str, a: Act) -> crate::api_error::ApiResult<()> {
    act(role, me, a).map_err(|why| crate::api_error::ApiError::new(StatusCode::FORBIDDEN, why))
}

#[cfg(test)]
mod act_tests {
    use super::*;

    /// Each workspace rule by role, for oneself and for another member.
    #[test]
    fn each_role_may_what_the_shared_rules_say() {
        let roles = [Role::Guest, Role::Member, Role::Owner];
        for role in roles {
            let owns = role == Role::Owner;
            assert!(act(role, "me", Act::Post { with_agent: false }).is_ok(), "{role:?} could not chat");
            assert_eq!(act(role, "me", Act::Post { with_agent: true }).is_ok(), role != Role::Guest, "{role:?} with the agent");
            assert!(act(role, "me", Act::Remove { person: "me" }).is_ok(), "{role:?} could not leave");
            assert_eq!(act(role, "me", Act::Remove { person: "you" }).is_ok(), owns, "{role:?} removed another");
            assert!(act(role, "me", Act::DeleteFile { by: "me" }).is_ok());
            assert_eq!(act(role, "me", Act::DeleteFile { by: "you" }).is_ok(), owns, "{role:?} deleted another's file");
            assert!(act(role, "me", Act::LinkChannel { owner: Some("me") }).is_ok());
            assert_eq!(act(role, "me", Act::LinkChannel { owner: Some("you") }).is_ok(), owns);
            assert_eq!(act(role, "me", Act::LinkChannel { owner: None }).is_ok(), owns, "{role:?} untied a channel");
        }
        assert_eq!(act(Role::Guest, "me", Act::Post { with_agent: true }), Err("a guest can read and chat, and cannot have the agent act"));
        assert_eq!(act(Role::Member, "me", Act::Remove { person: "you" }), Err("only the shared project's owner removes someone else"));
    }
}
