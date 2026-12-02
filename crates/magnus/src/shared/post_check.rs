//! The checks an answer passes before it leaves its person by itself: a
//! shared chat's answer posting into its conversation, or an outside
//! agent's reply. The scrubber, the run's taint, the outgoing classifier
//! and Auto Review each may only hold it; a held answer stays with its
//! person, with the reason, for them to share or not. An answer the person
//! shares by hand is their own act and does not come here. See
//! decisions/2026-11-23-lane-releases-pass-the-boundary.md and
//! decisions/2026-11-27-retire-missions-from-projects.md.

use crate::auto_review::Verdict;
use crate::boundary::{Action, Facts, Issuer, Shown};
use crate::compartment::query_gate::scrub_check;
use crate::kernel::Kernel;
use crate::state::Run;
use crate::tools::{Audience, Label, Risk};
use serde_json::Value;

/// What a shared chat's answer is judged as: a post into the conversation.
pub(crate) const POST_TOOL: &str = "shared_chat_answer";
/// Why the run's taint holds it, as its owner reads it.
const TAINTED: &str = "your agent read content from outside (an email, a page, a message) while holding your private data, so you decide whether this goes to ";

/// What the checks said: post it, or hold it and why.
#[derive(Debug, PartialEq)]
pub(crate) enum Gate {
    Post,
    Hold { why: String, scrub_flagged: bool },
}

fn hold(why: impl Into<String>) -> Gate {
    Gate::Hold { why: why.into(), scrub_flagged: false }
}

/// A finished answer that would leave its person by itself, as the checks
/// judge it: the run that made it, what it is judged as (`tool` of `app`),
/// who reads it, and what covers it.
pub(crate) struct Send<'a> {
    pub run: &'a Run,
    pub call_id: String,
    pub tool: &'static str,
    pub app: &'static str,
    pub audience: Audience,
    pub input: Value,
    pub readers: (&'static str, Vec<String>),
    pub text: &'a str,
    /// What else goes with the text, shown to Auto Review beside it (the
    /// files it made or changed in the project).
    pub content: Vec<(String, String)>,
    /// Where it goes, as its owner reads why the taint held it.
    pub to: &'static str,
    /// Why it may go, as Auto Review is told.
    pub standing: String,
    /// Whether the person set up what covers it (a standing release).
    pub covered: bool,
    /// The shared project it stays in, whose words the run started with
    /// (its room or one of its chats); `None` for an outside agent.
    pub within: Option<&'a str>,
}

/// The checks that rest on no model's word: the scrubber, and the run's
/// taint (it read content from outside while holding private data).
fn first_holds(text: &str, run: &Run, to: &str, within: Option<&str>) -> Option<Gate> {
    if let Some(reason) = scrub_check(text) {
        return Some(Gate::Hold { why: format!("the scrubber flagged it: {reason}"), scrub_flagged: true });
    }
    (run.outside && holds_private_for(run, within)).then(|| hold(format!("{TAINTED}{to}")))
}

/// Whether a run holds private data a send to `within` (its own shared
/// project) or past it may not carry after an outside read. A run asked in
/// a shared chat starts private for the chat's words, so they are never
/// filed as public; those words going back to the same project leak
/// nothing, and neither do the project's own knowledge and files. What
/// holds such a post is private data from anywhere else: a person's app, a
/// named source it started with, or another shared project
/// (2026-11-28-projects-without-hoops).
pub(crate) fn holds_private_for(run: &Run, within: Option<&str>) -> bool {
    let Some(workspace) = within else { return run.private };
    let own = crate::shared::project_source(workspace);
    run.read_private || run.private_from.iter().any(|from| !from.is_empty() && *from != own)
}

impl Kernel {
    /// Every check of a send that would leave by itself, in order, each of
    /// which may only hold: the scrubber, the run's taint, the outgoing
    /// classifier and Auto Review (outside agents' replies come here too).
    pub(crate) async fn checked_send(&self, send: Send<'_>) -> Gate {
        if let Some(g) = first_holds(send.text, send.run, send.to, send.within) {
            return g;
        }
        self.judged(send).await
    }

    /// The outgoing classifier, then Auto Review judging the send.
    async fn judged(&self, send: Send<'_>) -> Gate {
        let Send { run, call_id, tool, app, audience, input, readers, text, content, covered, standing, .. } = send;
        let action = Action { run: run.id.clone(), call_id: call_id.clone(), step_id: String::new(), tool: tool.into(), input, issuer: Issuer::Model };
        let content = std::iter::once(("text".to_string(), text.to_string())).chain(content).map(|(k, v)| (k, Value::String(v))).collect();
        let shown = Shown { recipients: [(readers.0.to_string(), readers.1)].into(), content, bound: Default::default(), sent: None };
        let hash = shown.hash(tool, &action.input);
        match self.outgoing_finding(&action, &action.input, run).await {
            None => return hold("the outgoing classifier could not be reached"),
            Some(Some(finding)) => return hold(format!("the outgoing classifier found something sensitive: {finding}")),
            Some(None) => {}
        }
        let facts =
            Facts { name: tool.into(), app: app.into(), risk: Risk::ReversibleWrite, label: Label::PRINCIPAL, audience, connector: None, remote: tool.into(), reaches_self: false };
        let verdict = self.auto_review_found(&action, &facts, run, Some(&shown), &hash, &standing, Some(None)).await;
        match verdict {
            // As for any boundary action (`asks::settle`): an allow acts
            // alone where the owner's policy delegates, or where the person
            // set up what covers it (their standing release).
            Ok(Verdict::Allow(_)) if self.auto_review_acts() || covered => Gate::Post,
            Ok(Verdict::Allow(_)) => hold("the owner's policy does not let Auto Review decide this alone"),
            Ok(Verdict::Deny(why) | Verdict::Ask(why)) => hold(format!("Auto Review held it: {why}")),
            Err(e) => {
                tracing::warn!("Auto Review of {call_id}: {e:#}");
                hold("Auto Review could not be reached")
            }
        }
    }
}
