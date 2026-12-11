//! The routine catalogue: ready-made routines a person installs with one tap
//! (`catalog/routines/<id>.toml`, decisions/2026-11-28-routine-catalogue-entries.md).
//! The entries are compiled into the server beside the connector catalog
//! and checked at startup: a broken entry stops the server and names its
//! file, as does a connector in `requires` that the catalog does not ship.
//! `GET /v1/routines/catalog` gives a signed-in person every entry, the ones
//! they can run with the apps they have connected first.

use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::{extract::State, Json};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

/// Each entry, by its file name.
const SOURCES: &[(&str, &str)] = &[
    ("morning-brief.toml", include_str!("../../../catalog/routines/morning-brief.toml")),
    ("evening-loose-ends.toml", include_str!("../../../catalog/routines/evening-loose-ends.toml")),
    ("unanswered-sent-mail.toml", include_str!("../../../catalog/routines/unanswered-sent-mail.toml")),
    ("decline-cold-outreach.toml", include_str!("../../../catalog/routines/decline-cold-outreach.toml")),
    ("channel-catchup.toml", include_str!("../../../catalog/routines/channel-catchup.toml")),
    ("po-confirmation-chase.toml", include_str!("../../../catalog/routines/po-confirmation-chase.toml")),
    ("shipments-due-today.toml", include_str!("../../../catalog/routines/shipments-due-today.toml")),
    ("late-delivery-sweep.toml", include_str!("../../../catalog/routines/late-delivery-sweep.toml")),
    ("supplier-price-list-watch.toml", include_str!("../../../catalog/routines/supplier-price-list-watch.toml")),
    ("supplier-rfq.toml", include_str!("../../../catalog/routines/supplier-rfq.toml")),
    ("overdue-invoices.toml", include_str!("../../../catalog/routines/overdue-invoices.toml")),
    ("monday-ar-summary.toml", include_str!("../../../catalog/routines/monday-ar-summary.toml")),
    ("payment-matching.toml", include_str!("../../../catalog/routines/payment-matching.toml")),
    ("bills-due-this-week.toml", include_str!("../../../catalog/routines/bills-due-this-week.toml")),
    ("invoice-po-match.toml", include_str!("../../../catalog/routines/invoice-po-match.toml")),
    ("unanswered-customers.toml", include_str!("../../../catalog/routines/unanswered-customers.toml")),
    ("refund-requests.toml", include_str!("../../../catalog/routines/refund-requests.toml")),
    ("reconnect-quiet-customers.toml", include_str!("../../../catalog/routines/reconnect-quiet-customers.toml")),
    ("meeting-briefing.toml", include_str!("../../../catalog/routines/meeting-briefing.toml")),
    ("post-meeting-follow-ups.toml", include_str!("../../../catalog/routines/post-meeting-follow-ups.toml")),
    ("meeting-action-items.toml", include_str!("../../../catalog/routines/meeting-action-items.toml")),
    ("meeting-requests.toml", include_str!("../../../catalog/routines/meeting-requests.toml")),
    ("friday-expenses.toml", include_str!("../../../catalog/routines/friday-expenses.toml")),
    ("monday-stock-count.toml", include_str!("../../../catalog/routines/monday-stock-count.toml")),
    ("month-end-reminders.toml", include_str!("../../../catalog/routines/month-end-reminders.toml")),
    ("weekly-status-digest.toml", include_str!("../../../catalog/routines/weekly-status-digest.toml")),
    ("exec-brief.toml", include_str!("../../../catalog/routines/exec-brief.toml")),
    ("market-matrix.toml", include_str!("../../../catalog/routines/market-matrix.toml")),
    ("pr-review-queue.toml", include_str!("../../../catalog/routines/pr-review-queue.toml")),
    ("failing-build.toml", include_str!("../../../catalog/routines/failing-build.toml")),
];

/// The catalogue's categories, in the order the page shows them.
pub const CATEGORIES: [&str; 7] = ["Inbox", "Purchasing", "Receivables", "Payables", "Customers", "Meetings", "Office ops"];

/// The `when` of a routine the person starts themselves, in a chat.
pub const ON_DEMAND: &str = "on-demand";

/// Who an installed routine belongs to. Only the person's own Magnus for
/// now: the company's is not built (decisions/2026-11-28-onboarding-in-magnus.md).
const PRINCIPALS: [&str; 1] = ["person"];

/// The longest a one-line field may be, in characters.
const LINE_MAX_CHARS: usize = 120;

/// Words that make instructions a reasoning script, which the spec rules
/// out: instructions say what the work is and what done looks like.
const SCRIPT_WORDS: [&str; 5] = ["think about", "think through", "first think", "step by step", "let's "];

/// One entry as its file has it.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Routine {
    pub id: String,
    pub title: String,
    /// One line: what done looks like.
    pub outcome: String,
    pub category: String,
    /// The connectors it works through, any one of them; none for work that
    /// needs no app.
    #[serde(default)]
    pub requires: Vec<String>,
    /// A default schedule in the schedule API's `daily_at` words ("weekdays
    /// 08:00", "weekly mon 09:00", "monthly 25 09:00", "17:30"), or
    /// `on-demand`.
    pub when: String,
    /// What the work is, what done looks like and the systems involved.
    /// `{key}` stands for an input's value.
    pub instructions: String,
    #[serde(default)]
    pub inputs: Vec<Input>,
    /// Whether it runs once for each connected account in `requires`.
    #[serde(default)]
    pub per_account: bool,
    pub principal: String,
    /// Optional compiled hybrid workflow specification (`workflow::ir::WorkflowSpec`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<crate::workflow::WorkflowSpec>,
}

/// What the person fills in at install.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub placeholder: String,
    /// The value it starts with, where one is obvious.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// The catalogue as `GET /v1/routines/catalog` sends it.
#[derive(Serialize, Debug)]
pub struct Catalogue {
    pub routines: Vec<Entry>,
}

/// One entry for one person.
#[derive(Serialize, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub outcome: String,
    pub category: String,
    pub requires: Vec<App>,
    /// The person has one of `requires` connected, or it needs none.
    pub available: bool,
    pub when: String,
    pub inputs: Vec<Input>,
    pub per_account: bool,
    pub instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<crate::workflow::WorkflowSummary>,
}

/// A connector an entry works through, and whether the person has it.
#[derive(Serialize, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

/// Every entry, checked; the error names the file at fault.
pub fn load() -> Result<&'static [Routine], String> {
    static ALL: OnceLock<Result<Vec<Routine>, String>> = OnceLock::new();
    ALL.get_or_init(|| {
        let known: BTreeSet<String> = crate::catalog::manifests().iter().map(|m| m.id.clone()).collect();
        parse_all(SOURCES, &known)
    })
    .as_ref()
    .map(Vec::as_slice)
    .map_err(Clone::clone)
}

/// The checked entries. Startup refuses a broken catalogue (`load`), so
/// this is empty only in a process that never started the server.
pub fn routines() -> &'static [Routine] {
    load().unwrap_or(&[])
}

/// Look up one catalog routine by its slug id.
pub fn by_id(id: &str) -> Option<&'static Routine> {
    routines().iter().find(|r| r.id == id)
}

/// Parse and check each file. `known` is the connector ids the catalog ships.
pub fn parse_all(sources: &[(&str, &str)], known: &BTreeSet<String>) -> Result<Vec<Routine>, String> {
    let mut out: Vec<Routine> = Vec::with_capacity(sources.len());
    for (file, text) in sources {
        let r = parse(file, text, known).map_err(|e| format!("catalog/routines/{file}: {e}"))?;
        if out.iter().any(|o| o.id == r.id) {
            return Err(format!("catalog/routines/{file}: the id {} is used twice", r.id));
        }
        out.push(r);
    }
    Ok(out)
}

/// One file, parsed and checked.
pub fn parse(file: &str, text: &str, known: &BTreeSet<String>) -> Result<Routine, String> {
    let mut r: Routine = toml::from_str(text).map_err(|e| e.to_string())?;
    r.instructions = r.instructions.trim().to_string();
    check(file, &r, known)?;
    Ok(r)
}

fn check(file: &str, r: &Routine, known: &BTreeSet<String>) -> Result<(), String> {
    let slug = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !slug(&r.id) {
        return Err(format!("the id {:?} must be lowercase letters, digits and dashes", r.id));
    }
    if file.strip_suffix(".toml") != Some(r.id.as_str()) {
        return Err(format!("the id {} must match the file name", r.id));
    }
    for (name, v) in [("title", &r.title), ("outcome", &r.outcome)] {
        if v.trim().is_empty() || v.contains('\n') || v.chars().count() > LINE_MAX_CHARS {
            return Err(format!("{name} must be one line of at most {LINE_MAX_CHARS} characters"));
        }
    }
    if !CATEGORIES.contains(&r.category.as_str()) {
        return Err(format!("the category {:?} is not one of {}", r.category, CATEGORIES.join(", ")));
    }
    for c in &r.requires {
        if !known.contains(c) {
            return Err(format!("requires the connector {c:?}, which the catalog does not ship"));
        }
    }
    if r.per_account && r.requires.is_empty() {
        return Err("per_account needs the connectors it runs once for in requires".into());
    }
    if r.when != ON_DEMAND {
        let wall = r.when.trim().to_ascii_lowercase();
        if wall.starts_with("once") || crate::cadence::rule_of(&serde_json::json!({ "daily_at": r.when }), 0).is_err() {
            return Err(format!("when {:?} must be {ON_DEMAND} or a repeating schedule such as \"weekdays 08:00\"", r.when));
        }
    }
    if !PRINCIPALS.contains(&r.principal.as_str()) {
        return Err(format!("the principal {:?} must be one of {}", r.principal, PRINCIPALS.join(", ")));
    }
    if r.instructions.is_empty() {
        return Err("the instructions are empty".into());
    }
    let lower = r.instructions.to_ascii_lowercase();
    if let Some(w) = SCRIPT_WORDS.iter().find(|w| lower.contains(*w)) {
        return Err(format!("the instructions read as a reasoning script ({w:?}): say what the work is and what done looks like"));
    }
    let mut keys = BTreeSet::new();
    for i in &r.inputs {
        if !slug(&i.key) || i.key.contains('-') || i.label.trim().is_empty() {
            return Err(format!("the input {:?} needs a lowercase key and a label", i.key));
        }
        if !keys.insert(i.key.as_str()) {
            return Err(format!("the input {} is listed twice", i.key));
        }
        if !r.instructions.contains(&format!("{{{}}}", i.key)) {
            return Err(format!("the input {} is not used in the instructions as {{{}}}", i.key, i.key));
        }
    }
    for used in placeholders(&r.instructions) {
        if !keys.contains(used.as_str()) {
            return Err(format!("the instructions use {{{used}}}, which is not an input"));
        }
    }
    if let Some(wf) = &r.workflow {
        let known_tools = crate::workflow::known_tools_for(Some(known));
        let plan = crate::workflow::validate_spec(wf, Some(&known_tools)).map_err(|e| format!("workflow is invalid: {e}"))?;
        if !r.requires.is_empty() {
            for conn in &plan.referenced_connectors {
                if !r.requires.contains(conn) {
                    return Err(format!("workflow references connector {conn:?}, which is not listed in requires"));
                }
            }
        }
    }
    Ok(())
}

/// Each `{key}` the instructions use.
fn placeholders(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                out.push(after[..close].to_string());
                rest = &after[close + 1..];
            }
            None => {
                out.push(after.to_string());
                break;
            }
        }
    }
    out
}

/// The catalogue for one person: `connected` is the connector ids they have
/// connected, and `name` gives a connector's name.
pub fn for_person(all: &[Routine], connected: &BTreeSet<String>, name: impl Fn(&str) -> String) -> Catalogue {
    let mut routines: Vec<Entry> = all
        .iter()
        .map(|r| {
            let requires: Vec<App> = r.requires.iter().map(|c| App { id: c.clone(), name: name(c), connected: connected.contains(c) }).collect();
            let available = requires.is_empty() || requires.iter().any(|a| a.connected);
            Entry {
                id: r.id.clone(),
                title: r.title.clone(),
                outcome: r.outcome.clone(),
                category: r.category.clone(),
                requires,
                available,
                when: r.when.clone(),
                inputs: r.inputs.clone(),
                per_account: r.per_account,
                instructions: r.instructions.clone(),
                workflow: r.workflow.as_ref().and_then(|w| crate::workflow::validate_spec(w, None).ok().map(|p| p.summary())),
            }
        })
        .collect();
    let order = |c: &str| CATEGORIES.iter().position(|k| *k == c).unwrap_or(CATEGORIES.len());
    routines.sort_by(|a, b| b.available.cmp(&a.available).then(order(&a.category).cmp(&order(&b.category))).then(a.title.cmp(&b.title)));
    Catalogue { routines }
}

/// `GET /v1/routines/catalog`.
pub async fn catalog_route(State(k): State<Arc<Kernel>>, Caller(p): Caller) -> Json<Catalogue> {
    let connected: BTreeSet<String> = k.connectors().into_iter().filter(|c| k.connected(c, &p.id) && !k.lapsed(c, &p.id)).map(|c| c.name).collect();
    let name = |id: &str| crate::catalog::manifest(id).map(|m| m.name.clone()).unwrap_or_else(|| id.to_string());
    Json(for_person(routines(), &connected, name))
}

#[cfg(test)]
#[path = "routines_tests.rs"]
mod tests;
