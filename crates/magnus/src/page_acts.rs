//! What an act on a public page sends, after the work has read private data
//! and untrusted content (decisions/2026-11-30-taint-gates-what-is-sent.md).
//!
//! The public browser holds no sign-in, so an act on its page sends only
//! what the act itself carries:
//! - a click, or a choice among a list's own options, sends which of the
//!   page's own elements was chosen, and nothing the model wrote;
//! - typed text sends that text, so it must be the person's own: words they
//!   wrote in this work or its thread, or their own email address.
//!
//! The page must be one this run opened, and opening it passed the address
//! rule (`web_reads`). Anything else typed is refused with what to do: ask
//! the person in the chat, whose answer is then theirs to type.
//!
//! Which link or button is chosen still says a little: a few bits a step,
//! the channel that leaked a name, city and employer from Claude's web
//! fetch in July 2026 by chaining many pages. So such a run takes at most
//! `MAX_PAGE_STEPS_PER_TAINTED_RUN` of them; longer browsing goes to
//! `research_web`, which holds nothing private.
use crate::boundary::Action;
use crate::kernel::Kernel;
use crate::run_words::Source;
use crate::state::{Run, State};
use crate::tool_registry::{web_read, WebRead};
use anyhow::Result;

/// Whose words may be typed into a page: the person's, and a schedule they set up.
const TYPED_TRUST: &[Source] = &[Source::Person, Source::Schedule];

/// How many pages a run that has read private data and untrusted content
/// may open and act on: an unsubscribe or a sign-up takes a handful.
pub(crate) const MAX_PAGE_STEPS_PER_TAINTED_RUN: usize = 40;

/// The acts on a public page this rule checks.
const PAGE_ACTS: &[&str] = &["browser_click", "browser_select", "browser_type"];

/// Why a step past the limit is refused.
pub(crate) const TOO_MANY_STEPS: &str = "this work has read private data and untrusted content and has already opened or acted on as many pages as such work may; for more browsing call research_web with a clean public question, which runs where nothing private is held";

/// Whether this tool opens a page by address or acts on one.
fn is_page_step(tool: &str) -> bool {
    web_read(tool) == WebRead::OpensUrl || PAGE_ACTS.contains(&tool)
}

/// The pages this run has opened and acted on.
pub(crate) fn page_steps(s: &State, run: &str) -> usize {
    s.runs.get(run).map_or(0, |r| r.intents.values().filter(|i| is_page_step(&i.tool) && i.result.as_ref().is_some_and(|res| !res.is_error)).count())
}

/// Why an act on a page the run has not opened is refused.
pub(crate) const NO_PAGE: &str = "open the page with browser_navigate in this work first: an act goes only to a page this work opened";

/// Why typed text that is not the person's is refused.
pub(crate) const NOT_GIVEN: &str = "this text is not something the person wrote or their own email address, and this work has read private data and untrusted content, so typing it into a public page could send their data out. Ask the person for it in the chat; what they write can then be typed";

/// Why another act on a public page is refused: only clicks, choices and
/// typing are acts this rule knows.
pub(crate) const UNKNOWN_ACT: &str = "this act on a public page is not one that can be checked for what it sends after the work read private data and untrusted content; use browser_click, browser_select or browser_type";

/// Whether `text` is the person's own: in their words as a whole phrase
/// (not part of a longer word), or their own email address.
pub(crate) fn given(text: &str, said: &[&str], own: Option<&str>) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return true;
    }
    if own.is_some_and(|o| o.trim().eq_ignore_ascii_case(text)) {
        return true;
    }
    let want = text.to_lowercase();
    said.iter().any(|s| {
        let s = s.to_lowercase();
        s.match_indices(&want).any(|(at, m)| {
            let before = s[..at].chars().next_back();
            let after = s[at + m.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

impl Kernel {
    /// Some(why) when this step would pass the limit of a tainted run.
    pub(crate) fn page_step_refusal(&self, a: &Action) -> Option<&'static str> {
        (is_page_step(&a.tool) && self.read(|s| page_steps(s, &a.run)) >= MAX_PAGE_STEPS_PER_TAINTED_RUN).then_some(TOO_MANY_STEPS)
    }

    /// Ok(None) when this act on the public page sends nothing the person
    /// did not give; Ok(Some(why)) when it is refused.
    pub(crate) async fn page_act_refusal(&self, a: &Action, run: &Run) -> Result<Option<&'static str>> {
        if self.read(|s| crate::web_reads::page_host(s, &a.run)).is_none() {
            return Ok(Some(NO_PAGE));
        }
        match a.tool.as_str() {
            "browser_click" | "browser_select" => Ok(None),
            "browser_type" => {
                let words = self.run_words(run).await?;
                let said = words.said_lately(TYPED_TRUST, crate::envelope::resolve::EARLIER_MESSAGES_MAX);
                let own = self.accounts.local_person(&run.person).and_then(|p| p.email);
                let text = a.input["text"].as_str().unwrap_or_default();
                Ok((!given(text, &said, own.as_deref())).then_some(NOT_GIVEN))
            }
            _ => Ok(Some(UNKNOWN_ACT)),
        }
    }
}

#[cfg(test)]
#[path = "page_acts_tests.rs"]
mod tests;
