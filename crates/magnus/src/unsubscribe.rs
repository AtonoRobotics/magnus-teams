//! Unsubscribing from a mailing list by the sender's own header
//! (decisions/2026-11-30-unsubscribe-by-the-senders-own-header.md).
//!
//! The model names a message, never a link. The kernel reads that message
//! through the person's own sign-in (`authorised_read`) and takes the
//! List-Unsubscribe data its connector returns as `unsubscribe`:
//! `{"https": [urls], "mailto": [mailto URIs], "one_click": bool}`, or
//! `null` when the message has none. Every
//! address in it is the sender's, so it carries nothing the model added:
//! - one-click (RFC 8058): a POST of the fixed body to the sender's address;
//!   when it does not confirm (a redirect, a refusal, no answer), that same
//!   address is the page to finish on, as below;
//! - a page only: that exact address becomes a source for the provenance
//!   rule (`web_reads`), so the model may open it, and only it;
//! - a mail address only: said, for an ordinary send through the gates;
//! - none: said.
//!
//! An address read from the body of a mail stays what it was: the model may
//! have written it there itself (a draft, read back), so the general rule is
//! untouched. A header is not the model's to write, and the person's own
//! drafts and sent mail are not read for one.
use crate::apps::CallError;
use crate::authorised_read::{Refused, SideRead, Within};
use crate::boundary::{Action, Shown};
use crate::config::Person;
use crate::kernel::Kernel;
use crate::run::admission::Refusal;
use crate::state::Run;
use serde_json::{json, Value};

/// The tool's name.
pub(crate) const TOOL: &str = "unsubscribe";

/// The mail apps whose message read returns the sender's unsubscribe header.
pub(crate) const MAIL_APPS: [&str; 2] = ["google", "microsoft"];

/// The read tool each mail app answers with a whole message.
fn mail_read(app: &str) -> Option<&'static str> {
    match app {
        "google" => Some("gmail_get_message"),
        "microsoft" => Some("outlook_get_message"),
        _ => None,
    }
}

/// What a message's own unsubscribe header lets the kernel do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// RFC 8058: POST `List-Unsubscribe=One-Click` to `url`.
    OneClick { url: String, host: String },
    /// A page the sender gave, to be opened.
    Page { url: String, host: String },
    /// A mail to `to`, with the `subject` the list asks for, unsubscribes;
    /// `mailto` is the header's own URI.
    Mail { to: String, subject: Option<String>, mailto: String },
    /// The message carries no usable unsubscribe header.
    Nothing,
    /// The person's own draft or sent mail: no sender's header to act on.
    Own,
}

impl Plan {
    /// Where it goes: the list's host, or the address a mail would go to.
    pub(crate) fn destination(&self) -> Option<&str> {
        match self {
            Plan::OneClick { host, .. } | Plan::Page { host, .. } => Some(host),
            Plan::Mail { to, .. } => Some(to),
            Plan::Nothing | Plan::Own => None,
        }
    }

    /// The exact address it acts on, which an approval holds for.
    fn address(&self) -> Option<&str> {
        match self {
            Plan::OneClick { url, .. } | Plan::Page { url, .. } => Some(url),
            Plan::Mail { mailto, .. } => Some(mailto),
            Plan::Nothing | Plan::Own => None,
        }
    }

    /// What leaves when the kernel carries it out (`Shown::sent`): a
    /// one-click POST of RFC 8058's fixed body to the sender's own address;
    /// for a page or a mail address, nothing, the address is returned. The
    /// message id the tool is named by never leaves.
    pub(crate) fn sent(&self) -> Value {
        match self {
            Plan::OneClick { url, .. } => json!({ "request": "POST", "to": url, "body": crate::web::ONE_CLICK_BODY, "address_from": "the sender's List-Unsubscribe header" }),
            Plan::Page { url, .. } => json!({ "request": null, "returned": url, "address_from": "the sender's List-Unsubscribe header" }),
            Plan::Mail { mailto, .. } => json!({ "request": null, "returned": mailto, "address_from": "the sender's List-Unsubscribe header" }),
            Plan::Nothing | Plan::Own => json!({ "request": null }),
        }
    }
}

/// A web address of the header's: http or https with a host and no
/// credentials, and its host, lower case.
fn web_address(raw: &str) -> Option<(String, String)> {
    let raw = raw.trim().trim_start_matches('<').trim_end_matches('>');
    let u = url::Url::parse(raw).ok()?;
    if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    Some((raw.to_string(), u.host_str().filter(|h| !h.is_empty())?.to_lowercase()))
}

/// A mail address of the header's, a whole `mailto:` URI (RFC 6068) or a
/// bare address: the address, the subject it asks for, both decoded, and
/// the URI as given.
fn mail_address(raw: &str) -> Option<(String, Option<String>, String)> {
    let raw = raw.trim().trim_start_matches('<').trim_end_matches('>');
    let rest = if raw.len() > 7 && raw.is_char_boundary(7) && raw[..7].eq_ignore_ascii_case("mailto:") { &raw[7..] } else { raw };
    let decode = |s: &str| percent_encoding::percent_decode_str(s).decode_utf8_lossy().trim().to_string();
    let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
    let to = decode(to).to_lowercase();
    let (local, domain) = to.split_once('@')?;
    if local.is_empty() || !domain.contains('.') || to.contains(char::is_whitespace) || to.contains(',') {
        return None;
    }
    let subject = query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| k.eq_ignore_ascii_case("subject")).map(|(_, v)| decode(v)).filter(|v| !v.is_empty());
    Some((to, subject, format!("mailto:{rest}")))
}

/// Whether the message is the person's own: a draft or mail they sent
/// (Gmail's labels, Outlook's `draft`).
fn is_own(message: &Value) -> bool {
    message["draft"] == true || message["labels"].as_array().into_iter().flatten().any(|l| l == "DRAFT" || l == "SENT")
}

/// What the message's own unsubscribe header lets the kernel do. An https
/// address comes before an http one; one-click wants a web address.
pub(crate) fn plan(message: &Value) -> Plan {
    if is_own(message) {
        return Plan::Own;
    }
    let u = &message["unsubscribe"];
    let mut web: Vec<(String, String)> = u["https"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(web_address).collect();
    web.sort_by_key(|(url, _)| !url.starts_with("https:"));
    if let Some((url, host)) = web.into_iter().next() {
        return if u["one_click"] == true { Plan::OneClick { url, host } } else { Plan::Page { url, host } };
    }
    match u["mailto"].as_array().into_iter().flatten().filter_map(Value::as_str).find_map(mail_address) {
        Some((to, subject, mailto)) => Plan::Mail { to, subject, mailto },
        None => Plan::Nothing,
    }
}

/// Who sent the message, as the app gives it.
fn sender(message: &Value) -> String {
    let from = &message["from"];
    crate::tools::addresses(from).into_iter().next().or_else(|| from.as_str().map(String::from)).unwrap_or_else(|| "the sender".into())
}

/// The tools whose result says this app's mail is read: the tool is
/// offered only where one of them is.
pub(crate) fn reads_mail(specs: &[magnus_adapter_proto::ToolSpec]) -> bool {
    specs.iter().any(|t| MAIL_APPS.iter().filter_map(|app| mail_read(app).map(|r| format!("{app}__{r}"))).any(|name| t.name == name))
}

/// The plain words for a read that did not answer.
fn refused(app: &str, read: &str, id: &str, r: Refused) -> String {
    let none = "Nothing was unsubscribed.";
    match r {
        Refused::Unknown | Refused::NotConnected => format!("{app} is not connected for the person this task is for, so message {id} cannot be read. {none}"),
        Refused::NotARead => format!("{app}'s {read} is not classed as a read here, so message {id} cannot be read. {none}"),
        Refused::Held(h) => format!("{}. {none}", h.said()),
        Refused::NoRights => format!("the person does not have access to {app}. {none}"),
        Refused::Pin(why) => format!("{why}. {none}"),
        Refused::Denied(reason) => format!("policy forbids reading the message ({reason}). {none}"),
        Refused::Asks(_) => format!("policy asks before {app}'s message read, which no one can answer here. {none}"),
        Refused::Unjudged(e) | Refused::Secret(e) => format!("{e}. {none}"),
        Refused::Failed(text) => format!("{app} could not read message {id}: {text}. {none}"),
        Refused::Call(CallError::NotSent(m) | CallError::Unknown(m) | CallError::BadAnswer(m)) => format!("{app} could not be read: {m}. {none}"),
        Refused::Call(CallError::NeedsScope(_)) => format!("{app} wants more access to read message {id}. {none}"),
        Refused::Audit(e) => format!("{e:#}"),
    }
}

/// The message's sender and the decision about it, as text, error and data.
fn said(id: &str, message: &Value, plan: &Plan) -> (String, bool, Option<Value>) {
    let from = sender(message);
    match plan {
        Plan::Own => (format!("Message {id} is the person's own (a draft or mail they sent): it has no sender's unsubscribe header. Nothing was done."), true, None),
        Plan::Nothing => (
            format!("Message {id} from {from} carries no unsubscribe header, so Magnus cannot unsubscribe from it. The person can still use the link in the message themselves."),
            false,
            Some(json!({ "sender": from, "outcome": "no_header" })),
        ),
        Plan::Mail { to, subject, mailto } => {
            let with = subject.as_ref().map_or_else(|| " (any subject)".to_string(), |s| format!(" with the subject {s:?}"));
            (
                format!("{from}'s list unsubscribes by mail: a message to {to}{with} unsubscribes. Sent with the person's mail tools, it goes through the usual checks."),
                false,
                Some(json!({ "sender": from, "list": to, "outcome": "mail", "to": to, "subject": subject, "mailto": mailto })),
            )
        }
        Plan::Page { url, host } => (
            format!(
                "{from}'s list at {host} unsubscribes on its own page, not in one step: {url}, exactly the address the sender gave. browser_navigate opens it (web_fetch only reads it), browser_click presses its unsubscribe or confirm button, and the person's own address may be typed where it asks for one."
            ),
            false,
            Some(json!({ "sender": from, "list": host, "outcome": "page", "page": url })),
        ),
        // Carried out, not said: `Kernel::unsubscribe_tool`.
        Plan::OneClick { host, .. } => (format!("{from}'s list at {host} takes a one-click unsubscribe."), false, None),
    }
}

impl Kernel {
    /// The message the action names, read through the person's own sign-in,
    /// as the gate authorises any read and only where this run may read it.
    async fn unsubscribe_message(&self, a: &Action, run: &Run, person: &Person, stage: &str) -> std::result::Result<Value, String> {
        let app = a.input["app"].as_str().unwrap_or_default();
        let Some((&app, read_tool)) = MAIL_APPS.iter().find(|m| **m == app).and_then(|m| mail_read(m).map(|r| (m, r))) else {
            return Err(format!("app is {} or {}, the app the message is in. Nothing was unsubscribed.", MAIL_APPS[0], MAIL_APPS[1]));
        };
        let Some(id) = a.input["message_id"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            return Err("message_id names the message to unsubscribe from: its id as the mail app gave it. Nothing was unsubscribed.".into());
        };
        // The read is the run's own: one it may not make itself, it may not
        // make through this tool either.
        match self.admits(run, &format!("{app}__{read_tool}")) {
            Ok(()) => {}
            Err(Refusal::Halted { said, .. }) => return Err(said),
            Err(Refusal::Denied { why, .. }) => return Err(format!("{why}. Nothing was unsubscribed.")),
        }
        let within = Within { run, action: a, prefix: stage, stage, what: "message read" };
        let read = SideRead { person, app, read: read_tool, args: json!({ "message_id": id }), within: Some(within) };
        self.authorised_read(read).await.map_err(|r| refused(app, read_tool, id, r))
    }

    /// Where an unsubscribe goes, read at the gate from the message's own
    /// header: the list's host (or the address a mail would go to), with
    /// the sender shown and the exact address bound to an approval. Nothing
    /// is shown when the header gives nowhere to go.
    pub(crate) async fn unsubscribe_destinations(&self, a: &Action, run: &Run, person: &Person) -> std::result::Result<Option<Shown>, String> {
        let message = self.unsubscribe_message(a, run, person, "destinations").await?;
        let plan = plan(&message);
        let (Some(to), Some(address)) = (plan.destination(), plan.address()) else { return Ok(None) };
        Ok(Some(Shown {
            recipients: [("list".to_string(), vec![to.to_string()])].into(),
            content: [("sender".to_string(), json!(sender(&message)))].into(),
            bound: [("address".to_string(), json!(address))].into(),
            sent: Some(plan.sent()),
        }))
    }

    /// Carry out `unsubscribe`: read the message again, as its header is
    /// what decides, and act on it.
    pub(crate) async fn unsubscribe_tool(&self, a: &Action) -> anyhow::Result<(String, bool, Option<Value>)> {
        let Some(run) = self.read(|s| s.runs.get(&a.run).cloned()) else { return Ok(("no such run".into(), true, None)) };
        let Some(person) = self.person(&run.person) else { return Ok(("no such person".into(), true, None)) };
        let message = match self.unsubscribe_message(a, &run, &person, TOOL).await {
            Ok(m) => m,
            Err(why) => return Ok((why, true, None)),
        };
        let id = a.input["message_id"].as_str().unwrap_or_default().trim();
        let plan = plan(&message);
        let Plan::OneClick { url, host } = &plan else { return Ok(said(id, &message, &plan)) };
        let from = sender(&message);
        match self.web.post_form(url, crate::web::ONE_CLICK_BODY).await {
            Ok(status) if status.is_success() => Ok((
                format!("Unsubscribed from {from}'s list: {host} accepted the one-click unsubscribe (HTTP {}). Mail already on its way may still arrive.", status.as_u16()),
                false,
                Some(json!({ "sender": from, "list": host, "outcome": "unsubscribed", "status": status.as_u16() })),
            )),
            Ok(status) => {
                Ok(on_its_page(&from, url, host, &format!("answered the one-click unsubscribe with HTTP {}, not a confirmation", status.as_u16()), Some(status.as_u16())))
            }
            Err(e) => Ok(on_its_page(&from, url, host, &format!("could not be reached for the one-click unsubscribe ({e:#})"), None)),
        }
    }
}

/// A one-click unsubscribe that did not confirm (a redirect, a refusal, no
/// answer) is finished on the sender's own page: the same address, which
/// the header gave, so it becomes a source as a page-only header's does
/// (`web_reads::returned`). Not an error: the next step is the model's.
fn on_its_page(from: &str, url: &str, host: &str, what: &str, status: Option<u16>) -> (String, bool, Option<Value>) {
    (
        format!(
            "{host} {what}, so it is not confirmed. The sender's own unsubscribe page is exactly {url}: browser_navigate opens it and browser_click presses its unsubscribe or confirm button. The person can also use the link in the message themselves."
        ),
        false,
        Some(json!({ "sender": from, "list": host, "outcome": "page", "page": url, "one_click_status": status })),
    )
}

#[cfg(test)]
#[path = "unsubscribe_tests.rs"]
mod tests;
