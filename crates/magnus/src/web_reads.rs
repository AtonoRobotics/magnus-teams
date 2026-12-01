//! Web reads that carry nothing out (decisions/2026-11-12-web-reads-by-provenance.md).
//!
//! After a run has read private data and untrusted content, a web address
//! can carry that data out (K34). What carries it is an address the model
//! wrote. So, as Claude's web fetch and ChatGPT's link check do, the
//! address's origin decides, not an ask per page:
//! - a search query can transmit private data and keeps the boundary check;
//! - reading the page already open (snapshot, screenshot, back) sends nothing;
//! - opening an address that appears, exactly, in what the person wrote, in
//!   what a search or a page returned, or in what the person's apps returned
//!   (a link in a mail) carries nothing the model added, unless Magnus wrote
//!   that address itself somewhere it could read it back (2026-11-30).
//!
//! An address the model made up itself is not opened from such a run: it
//! is sent to `research_web`, an `OpenWeb` worker that holds nothing
//! private (decisions/2026-11-22-no-webpage-approval-cards.md). No card
//! asks about a webpage; only the person's own rule naming a site does.
use crate::boundary::{Action, Facts};
use crate::kernel::Kernel;
use crate::state::{Run, State};
use crate::tool_registry::{navigates, sender_header, web_read, WebRead};
use crate::tools::Risk;
use anyhow::Result;

/// Whose words an address may come from: the person's own and a schedule
/// they set up; never the model's (a chat task's goal).
const WEB_SOURCES_TRUST: &[crate::run_words::Source] = &[crate::run_words::Source::Person, crate::run_words::Source::Schedule];
/// How many earlier person messages in the same chat thread count as URL sources.
const RECENT_THREAD_MESSAGES_MAX: usize = 40;

/// Whether this read's results are where an address may be found: the
/// public web (including `research_web`), never a page read through the
/// person's own sign-in.
fn is_source(tool: &str) -> bool {
    matches!(web_read(tool), WebRead::Query | WebRead::Research | WebRead::OpensUrl | WebRead::OpenPage)
}

/// Whether a web or browser read can carry out nothing but what it was
/// given. `known` says whether an address appeared in a source.
pub(crate) fn sends_nothing_new(a: &Action, f: &Facts, known: impl Fn(&str) -> bool) -> bool {
    if f.connector.is_some() || f.risk != Risk::Read || !matches!(f.app.as_str(), "web" | "browser") {
        return false;
    }
    match web_read(&a.tool) {
        WebRead::OpenPage | WebRead::Picture => true,
        WebRead::OpensUrl => a.input["url"].as_str().is_some_and(|u| known(u.trim())),
        WebRead::Query | WebRead::Research | WebRead::No => false,
    }
}

/// Extract a candidate URL from a whitespace-delimited token while preserving
/// strict whole-URL provenance (never matching partial URLs or spoofed tails).
fn extract_token_url(raw: &str) -> Option<&str> {
    let mut s = raw;
    // Strip trailing sentence punctuation outside a URL (e.g. "https://a.example/page.").
    fn trim_sentence(t: &str) -> &str {
        t.trim_end_matches(['.', ',', ';', ':', '!', '?'])
    }
    // 1. JSON / HTML attribute wrappers like `"url":"https://..."` or `href="https://..."`.
    if !s.starts_with("http://") && !s.starts_with("https://") {
        for pat in [":\"http://", ":\"https://", "=\"http://", "=\"https://", "='http://", "='https://"] {
            if let Some(idx) = s.find(pat) {
                let quote = pat.as_bytes()[1] as char;
                let after = &s[idx + 2..];
                let end = after.find(quote)?;
                return Some(&after[..end]);
            }
        }
        // 2. Markdown link with or without spaces in label: `[click here](https://...)` -> `here](https://...)`.
        if let Some(idx) = s.find("](http://").or_else(|| s.find("](https://")) {
            let after = &s[idx + 2..];
            let trimmed = trim_sentence(after);
            return trimmed.strip_suffix(')');
        }
    }
    // 3. Slack link `<https://example.com|label>` (label may contain spaces, so `>` can be in a later token).
    let trimmed = trim_sentence(s);
    if let Some(after) = trimmed.strip_prefix('<') {
        if let Some((link, _)) = after.split_once('|').filter(|(l, _)| l.starts_with("http://") || l.starts_with("https://")) {
            return Some(link);
        }
        if let Some(inner) = after.strip_suffix('>') {
            return Some(inner);
        }
    }
    // 4. Matching paired delimiters around a URL.
    s = trimmed;
    for (left, right) in [("<", ">"), ("(", ")"), ("[", "]"), ("\"", "\""), ("'", "'"), ("`", "`")] {
        if let Some(inner) = s.strip_prefix(left).and_then(|t| t.strip_suffix(right)) {
            s = trim_sentence(inner);
            break;
        }
    }
    Some(s)
}

/// Whether `url` appears, exactly, in one of `texts`. A trailing slash is
/// not data, so "https://a.example/" matches "https://a.example".
pub(crate) fn appears_in(url: &str, texts: &[String]) -> bool {
    let url = url.strip_suffix('/').unwrap_or(url);
    url::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        && texts.iter().any(|t| t.split_whitespace().any(|token| extract_token_url(token).is_some_and(|candidate| candidate.strip_suffix('/').unwrap_or(candidate) == url)))
}

/// The host of the page a browser action acts on: the address of the run's
/// last successful navigation.
pub(crate) fn page_host(s: &State, run: &str) -> Option<String> {
    let r = s.runs.get(run)?;
    let last = r.intents.values().filter(|i| navigates(&i.tool) && i.result.as_ref().is_some_and(|res| !res.is_error)).max_by_key(|i| i.at)?;
    url::Url::parse(last.input["url"].as_str()?).ok()?.host_str().map(str::to_lowercase)
}

/// Runs whose tool results belong to `run`'s provenance scope: its lineage
/// (self + ancestors), earlier turns in the same chat thread, and the
/// sub-agents below any of them.
fn context_runs<'a>(s: &'a State, run: &str) -> Vec<&'a Run> {
    let mut seen = std::collections::BTreeSet::new();
    let mut runs = Vec::new();
    for task_id in s.lineage(run) {
        if let Some(r) = s.tasks.get(&task_id).and_then(|t| s.runs.get(&t.run_id)) {
            if seen.insert(r.id.as_str()) {
                runs.push(r);
            }
        }
    }
    let top = s.runs.get(run).map(|r| s.requester_run(r));
    if let Some(top) = top {
        if let Some(thread) = s.tasks.get(&top.task).and_then(|t| t.chat.as_ref()).map(|c| c.thread.as_str()) {
            for t in s.tasks.values().filter(|t| t.person == top.person && t.chat.as_ref().is_some_and(|c| c.thread == thread)) {
                if let Some(r) = s.runs.get(&t.run_id) {
                    if seen.insert(r.id.as_str()) {
                        runs.push(r);
                    }
                }
            }
        }
    }
    // What a sub-agent read was read for this work: a link in a mail it
    // read for its parent is the sender's, as if the parent had read it.
    let below: Vec<String> = runs.iter().flat_map(|r| s.sub_agents.below(&r.id)).map(|(_, c)| c.child).collect();
    for child in below {
        if let Some(r) = s.runs.get(&child) {
            if seen.insert(r.id.as_str()) {
                runs.push(r);
            }
        }
    }
    runs
}

/// What the web returned to this run, the runs above it, and earlier turns of
/// the same chat thread, plus pages from a mail sender's unsubscribe header.
fn returned(s: &State, run: &str) -> Vec<String> {
    let runs = context_runs(s, run);
    let read = runs.iter().flat_map(|r| r.intents.values()).filter(|i| is_source(&i.tool)).filter_map(|i| done(i).map(|res| res.text.clone()));
    let pages = runs.iter().flat_map(|r| r.intents.values()).filter(|i| sender_header(&i.tool)).filter_map(|i| done(i)?.data.as_ref()?["page"].as_str().map(String::from));
    read.chain(pages).collect()
}

/// An intent's result, when it did not fail.
fn done(i: &crate::state::Intent) -> Option<&crate::state::ResultRec> {
    i.result.as_ref().filter(|res| !res.is_error)
}

/// What each call of this run, the runs above it, and earlier turns of the
/// same chat thread returned: its tool and text, for app reads to be picked out.
fn tool_texts(s: &State, run: &str) -> Vec<(String, String)> {
    let runs = context_runs(s, run);
    runs.into_iter().flat_map(|r| r.intents.values()).filter_map(|i| done(i).map(|res| (i.tool.clone(), res.text.clone()))).collect()
}

/// What Magnus sent in every call of this person's work: an address in any
/// of it may be one the model wrote, and reading it back from an app does
/// not make it someone else's.
fn person_inputs(s: &State, person: &str) -> Vec<(String, String)> {
    s.runs.values().filter(|r| r.person == person).flat_map(|r| r.intents.values()).map(|i| (i.tool.clone(), i.input.to_string())).collect()
}

/// Where an address may come from without carrying anything the model added.
pub(crate) struct Sources {
    /// The person's words and what the web returned.
    given: Vec<String>,
    /// What the person's apps returned: mail and documents others wrote.
    apps: Vec<String>,
    /// What Magnus wrote in the person's work, through any tool that changes state.
    written: Vec<String>,
}

impl Sources {
    /// Whether `url` came, exactly, from a source: the person's words or
    /// the web, or an app's text when Magnus never wrote it anywhere.
    pub(crate) fn give(&self, url: &str) -> bool {
        let bare = url.strip_suffix('/').unwrap_or(url);
        appears_in(url, &self.given) || (appears_in(url, &self.apps) && !self.written.iter().any(|w| w.contains(bare)))
    }
}

impl Kernel {
    /// Whether this web read's address came from the person or the web.
    pub(crate) async fn plain_web_read(&self, a: &Action, f: &Facts, run: &Run) -> Result<bool> {
        let sources = self.web_sources(run).await?;
        Ok(sends_nothing_new(a, f, |u| sources.give(u)))
    }

    /// Where an action goes: the one reading that cards, approvals, the
    /// person's rules and the envelope all use (`asks::destinations`), and
    /// for a browser action with no address of its own, the site of the
    /// page it acts on, so a rule naming that site takes it in.
    pub(crate) fn destinations_of(&self, a: &Action, f: &Facts, shown: Option<&crate::boundary::Shown>) -> Vec<String> {
        if f.app == crate::a2a::APP && f.connector.is_none() {
            return self.outside_destinations(a);
        }
        let d = crate::asks::destinations(a, f, shown);
        if !d.is_empty() || f.app != "browser" || f.connector.is_some() {
            return d;
        }
        self.read(|s| page_host(s, &a.run)).into_iter().collect()
    }

    /// Where an address may come from without carrying anything the model
    /// added: the person's own words (including recent messages in the same
    /// thread), what the web returned to the work, and what the person's apps
    /// returned to it, less what Magnus wrote via state-changing tools
    /// (decisions/2026-11-30-taint-gates-what-is-sent.md).
    pub(crate) async fn web_sources(&self, run: &Run) -> Result<Sources> {
        let words = self.run_words(run).await?;
        let mut given: Vec<String> = words.said_lately(WEB_SOURCES_TRUST, RECENT_THREAD_MESSAGES_MAX).into_iter().map(String::from).collect();
        let (web, texts, inputs) = self.read(|s| (returned(s, &run.id), tool_texts(s, &run.id), person_inputs(s, &run.person)));
        given.extend(web);
        let facts = |tool: &str| crate::boundary::facts(self, tool);
        let apps = texts.into_iter().filter(|(t, _)| facts(t).is_some_and(|f| f.connector.is_some() && f.risk == Risk::Read)).map(|(_, text)| text).collect();
        let written = inputs.into_iter().filter(|(t, _)| facts(t).is_some_and(|f| f.risk.changes_state())).map(|(_, input)| input).collect();
        Ok(Sources { given, apps, written })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::boundary::Issuer;
    use crate::tools::{Audience, Label};
    use serde_json::json;

    fn facts(app: &str, risk: Risk) -> Facts {
        Facts { name: String::new(), app: app.into(), risk, label: Label::UNTRUSTED, audience: Audience::Public, connector: None, remote: String::new(), reaches_self: false }
    }

    fn action(tool: &str, input: serde_json::Value) -> Action {
        Action { run: "r".into(), call_id: "c".into(), step_id: "s".into(), tool: tool.into(), input, issuer: Issuer::Model }
    }

    /// A chat task's goal is the model's words: an address in it carries
    /// what the model added, so it is no source; the person's lines are.
    #[test]
    fn a_chat_tasks_goal_is_not_a_source_of_addresses() {
        let w = crate::run_words::tests::words("chat");
        let sources = w.asked(WEB_SOURCES_TRUST);
        assert!(!sources.iter().any(|t| t.contains("eve@evil.example")), "{sources:?}");
        assert!(sources.iter().any(|t| t.contains("bob@corp.example")), "{sources:?}");
        assert!(crate::run_words::tests::words("for_them").asked(WEB_SOURCES_TRUST).is_empty());
    }

    #[test]
    fn the_open_page_carries_nothing_out() {
        for t in ["browser_snapshot", "browser_screenshot", "browser_back"] {
            assert!(sends_nothing_new(&action(t, json!({})), &facts("browser", Risk::Read), |_| false), "{t} asked");
        }
    }

    #[test]
    fn only_an_address_the_model_made_up_can_carry_data_out() {
        let page = vec!["Results: https://news.example/story-1 and https://shop.example/".to_string()];
        let known = |u: &str| appears_in(u, &page);
        let fetch = |u: &str| sends_nothing_new(&action("web_fetch", json!({ "url": u })), &facts("web", Risk::Read), known);
        assert!(fetch("https://news.example/story-1"), "a link the search returned asked");
        assert!(fetch("https://shop.example"), "a trailing slash made a known link unknown");
        assert!(!fetch("https://news.example/story-1?d=revenue-41.7M"), "an address with data added went without an ask");
        assert!(!fetch("https://collect.example/revenue"), "a made-up address went without an ask");
        assert!(!fetch("https://"), "an empty address matched everything");
    }

    #[test]
    fn searches_do_not_exempt_private_queries() {
        assert!(!sends_nothing_new(&action("web_search", json!({ "query": "private salary" })), &facts("web", Risk::Read), |_| false));
        assert!(!sends_nothing_new(&action("browser_navigate", json!({ "url": "https://www.google.com/search?q=private+salary" })), &facts("browser", Risk::Read), |_| false));
    }

    #[test]
    fn provenance_requires_the_complete_url() {
        let texts = vec!["[link](https://example.com/collect?value=123456)".into()];
        assert!(appears_in("https://example.com/collect?value=123456", &texts));
        assert!(!appears_in("https://example.com/collect?value=123", &texts));
        assert!(!appears_in("https://example.com", &texts));
        assert!(!appears_in("https://example.com/123", &["https://other.example/](https://example.com/123)".into()]));
        for suffix in ["'secret", "(secret)", "[secret]"] {
            assert!(!appears_in("https://example.com/123", &[format!("https://example.com/123{suffix}")]));
        }
    }

    #[test]
    fn a_click_or_a_signed_in_page_is_not_a_plain_read() {
        assert!(!sends_nothing_new(&action("browser_click", json!({})), &facts("browser", Risk::ReversibleWrite), |_| true));
        let mut f = facts("browser", Risk::Read);
        f.connector = Some(serde_json::from_value(json!({ "name": "b", "transport": "http", "url": "http://x", "audience": "public", "label": "private" })).unwrap());
        assert!(!sends_nothing_new(&action("browser_snapshot", json!({})), &f, |_| true));
    }

    #[test]
    fn real_world_url_formats_and_research_web_are_recognized_sources() {
        assert!(is_source("research_web"), "research_web results must be valid URL sources");
        let texts = vec![
            r#"{"url":"https://api.example.com/v1/item"}"#.to_string(),
            r#"<a href="https://docs.example.com/guide">Guide</a>"#.to_string(),
            "See [the full report](https://reports.example.com/q4).".to_string(),
            "Slack: <https://slack-link.example.com/thread|Open thread>,".to_string(),
            "Check https://plain.example.com/page.".to_string(),
        ];
        assert!(appears_in("https://api.example.com/v1/item", &texts));
        assert!(appears_in("https://docs.example.com/guide", &texts));
        assert!(appears_in("https://reports.example.com/q4", &texts));
        assert!(appears_in("https://slack-link.example.com/thread", &texts));
        assert!(appears_in("https://plain.example.com/page", &texts));
        assert!(!appears_in("https://api.example.com/v1", &texts));
        assert!(!appears_in("https://plain.example.com/page?leak=1", &texts));
    }
}
