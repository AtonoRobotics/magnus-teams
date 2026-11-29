//! Who the person is and who they work with, so Magnus can know them
//! (onboarding discovery reads these; owner, 2026-11-29: "It should be used
//! with MSN if possible"): their Microsoft profile, manager and direct
//! reports, their mailbox's time zone, working hours and language, the
//! people they work with most, and their contacts, all from Microsoft
//! Graph. Each is a read. A sign-in from before these were asked for lacks
//! their access: the tool says so in one plain sentence, with the access it
//! wants, so the server shows the person that Outlook needs more access
//! (decisions/2026-11-29-connector-profile-contacts.md).

use super::API;
use magnus_brokered_kit::{https, send, Failure, Response, Tool};
use magnus_brokered_microsoft::{next_page, obj, page, query, s, HOST};
use serde_json::{json, Value};

/// The signed-in person's own profile, and their manager and reports (Graph
/// permissions reference: "allows the app to read the profile, and discover
/// relationships such as the group membership, reports, and manager of the
/// signed-in user only").
pub const USER_READ: &str = "https://graph.microsoft.com/User.Read";
/// The basic profile of people in the organisation, so a manager and
/// direct reports come with their names and addresses (`List directReports`:
/// least privileged "User.Read and User.ReadBasic.All").
pub const USER_READ_BASIC_ALL: &str = "https://graph.microsoft.com/User.ReadBasic.All";
/// The mailbox's time zone, working hours and language (`Get mailboxSettings`).
pub const MAILBOX_SETTINGS_READ: &str = "https://graph.microsoft.com/MailboxSettings.Read";
/// The people ranked by how much the person works with them (`List people`).
pub const PEOPLE_READ: &str = "https://graph.microsoft.com/People.Read";
/// The person's contacts (`List contacts`).
pub const CONTACTS_READ: &str = "https://graph.microsoft.com/Contacts.Read";

const PROFILE_SCOPES: &[&str] = &[USER_READ, USER_READ_BASIC_ALL, MAILBOX_SETTINGS_READ];

/// What a tool here says when the sign-in lacks the access it needs.
pub const RECONNECT: &str = "Reconnect Outlook in Apps to let Magnus read your profile and contacts.";

/// The people one call lists when it names no `max`, and the most it may name.
pub const PEOPLE_DEFAULT: u64 = 25;
pub const PEOPLE_MAX: u64 = 100;
/// The contacts one call lists when it names no `max`, and the most.
pub const CONTACTS_DEFAULT: u64 = 100;
pub const CONTACTS_MAX: u64 = 500;
/// With a query, the most contacts read to find the ones that match
/// (Graph's contacts take no search), a page of this many at a time.
pub const CONTACTS_SCANNED_MAX: usize = 1000;
const CONTACTS_PAGE_SIZE: usize = 100;
/// The most direct reports a profile names.
pub const DIRECT_REPORTS_MAX: u64 = 100;
/// The most pages one list reads, whatever each holds.
const PAGES_MAX: usize = 10;

const ME: &str = "/v1.0/me";
/// Where every next page these lists follow begins: the person's own.
const MINE: &str = "/v1.0/me/";
const USER_FIELDS: &str = "displayName,mail,userPrincipalName,jobTitle,department,companyName,officeLocation,preferredLanguage";
const COLLEAGUE_FIELDS: &str = "displayName,mail,userPrincipalName,jobTitle";
const PERSON_FIELDS: &str = "displayName,scoredEmailAddresses,jobTitle,department,companyName";
const CONTACT_FIELDS: &str = "displayName,emailAddresses,companyName,jobTitle,businessPhones,mobilePhone,homePhones";

/// One GET as the person to Graph: its answer as it came.
pub type Get<'a> = dyn FnMut(&str) -> Result<Response, Failure> + 'a;

fn live(token: &str) -> impl FnMut(&str) -> Result<Response, Failure> + '_ {
    move |path: &str| {
        let s = https(&format!("{HOST}:443")).map_err(|e| format!("{e}. Nothing was changed."))?;
        send(s, "GET", HOST, path, token, "application/json", None).map_err(Failure::NotDone)
    }
}

/// A want of access said as the one thing to do, asking for `wants`.
pub fn reconnect(f: Failure, wants: &[&str]) -> Failure {
    match f {
        Failure::NeedsScope(..) => Failure::NeedsScope(RECONNECT.into(), wants.iter().map(|s| s.to_string()).collect()),
        other => other,
    }
}

fn answer(r: &Response, wants: &[&str]) -> Result<Value, Failure> {
    if r.status >= 400 {
        return Err(reconnect(API.explain(r, false), wants));
    }
    API.json(&r.body, false)
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn count(a: &Value, default: u64, cap: u64) -> usize {
    a["max"].as_u64().unwrap_or(default).clamp(1, cap) as usize
}

/// A list's pages, by the next page Graph names, until `max` are found,
/// the list ends, or `PAGES_MAX` pages are read.
fn collect(get: &mut Get, first: String, max: usize, wants: &[&str]) -> Result<Vec<Value>, Failure> {
    let mut found = vec![];
    let mut path = first;
    for _ in 0..PAGES_MAX {
        let r = answer(&get(&path)?, wants)?;
        found.extend(r["value"].as_array().into_iter().flatten().cloned());
        match next_page(&r) {
            Some(next) if found.len() < max => path = page(&next, MINE)?,
            _ => break,
        }
    }
    found.truncate(max);
    Ok(found)
}

/// A colleague as the profile names them.
fn colleague(u: &Value) -> Value {
    json!({ "name": text(&u["displayName"]), "email": text(&u["mail"]).or_else(|| text(&u["userPrincipalName"])), "job_title": text(&u["jobTitle"]) })
}

fn get_profile(_: &Value, t: &str) -> Result<Value, Failure> {
    profile(&mut live(t))
}

/// The person as Microsoft knows them: their profile, their manager (none
/// when Graph has none: 404) and direct reports, and their mailbox's time
/// zone, working hours and language. A manager or reports Graph will not
/// give (a personal account has neither) leave a note, not a failure.
pub fn profile(get: &mut Get) -> Result<Value, Failure> {
    let me = answer(&get(&format!("{ME}{}", query(&[("$select", Some(USER_FIELDS.into()))])))?, PROFILE_SCOPES)?;
    let settings = answer(&get(&format!("{ME}/mailboxSettings"))?, PROFILE_SCOPES)?;
    let mut notes = vec![];
    let r = get(&format!("{ME}/manager{}", query(&[("$select", Some(COLLEAGUE_FIELDS.into()))])))?;
    let manager = match r.status {
        404 => None,
        s if s >= 400 => {
            notes.push(format!("Outlook did not say who your manager is (HTTP {s})."));
            None
        }
        _ => Some(colleague(&API.json(&r.body, false)?)),
    };
    let r = get(&format!("{ME}/directReports{}", query(&[("$select", Some(COLLEAGUE_FIELDS.into())), ("$top", Some(DIRECT_REPORTS_MAX.to_string()))])))?;
    let reports: Vec<Value> = match r.status {
        404 => vec![],
        s if s >= 400 => {
            notes.push(format!("Outlook did not say who reports to you (HTTP {s})."));
            vec![]
        }
        _ => API.json(&r.body, false)?["value"].as_array().into_iter().flatten().map(colleague).collect(),
    };
    let hours = &settings["workingHours"];
    let working_hours = hours.is_object().then(|| {
        json!({
            "days": hours["daysOfWeek"].as_array().into_iter().flatten().filter_map(text).collect::<Vec<_>>(),
            "start": text(&hours["startTime"]), "end": text(&hours["endTime"]), "time_zone": text(&hours["timeZone"]["name"]),
        })
    });
    Ok(json!({
        "name": text(&me["displayName"]), "email": text(&me["mail"]).or_else(|| text(&me["userPrincipalName"])),
        "job_title": text(&me["jobTitle"]), "department": text(&me["department"]), "company": text(&me["companyName"]),
        "office": text(&me["officeLocation"]), "preferred_language": text(&me["preferredLanguage"]),
        "manager": manager, "direct_reports": reports,
        "time_zone": text(&settings["timeZone"]), "working_hours": working_hours, "language": text(&settings["language"]["locale"]),
        "notes": notes,
    }))
}

fn list_people(a: &Value, t: &str) -> Result<Value, Failure> {
    people(a, &mut live(t))
}

/// The people the person works with most, as Graph ranks them, or those
/// whose name or address matches the query.
pub fn people(a: &Value, get: &mut Get) -> Result<Value, Failure> {
    let max = count(a, PEOPLE_DEFAULT, PEOPLE_MAX);
    let words = s(a, "query").replace('"', "");
    let search = Some(words.trim()).filter(|w| !w.is_empty()).map(|w| format!("\"{w}\""));
    let q = query(&[("$top", Some(max.to_string())), ("$select", Some(PERSON_FIELDS.into())), ("$search", search)]);
    let found = collect(get, format!("{ME}/people{q}"), max, &[PEOPLE_READ])?;
    let person = |p: &Value| {
        json!({
            "name": text(&p["displayName"]),
            "emails": p["scoredEmailAddresses"].as_array().into_iter().flatten().filter_map(|e| text(&e["address"])).collect::<Vec<_>>(),
            "job_title": text(&p["jobTitle"]), "department": text(&p["department"]), "company": text(&p["companyName"]),
        })
    };
    Ok(json!({ "people": found.iter().map(person).collect::<Vec<_>>() }))
}

fn list_contacts(a: &Value, t: &str) -> Result<Value, Failure> {
    contacts(a, &mut live(t))
}

fn contact(c: &Value) -> Value {
    let phones: Vec<String> = c["businessPhones"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(std::iter::once(&c["mobilePhone"]))
        .chain(c["homePhones"].as_array().into_iter().flatten())
        .filter_map(text)
        .collect();
    json!({
        "name": text(&c["displayName"]),
        "emails": c["emailAddresses"].as_array().into_iter().flatten().filter_map(|e| text(&e["address"])).collect::<Vec<_>>(),
        "company": text(&c["companyName"]), "job_title": text(&c["jobTitle"]), "phones": phones,
    })
}

/// Whether a contact's name, address or company holds the words, in any case.
fn matches(c: &Value, words: &str) -> bool {
    let mut hay = vec![c["name"].as_str().unwrap_or_default().to_lowercase(), c["company"].as_str().unwrap_or_default().to_lowercase()];
    hay.extend(c["emails"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase));
    hay.iter().any(|h| h.contains(words))
}

/// The person's contacts by name, or those whose name, address or company
/// holds the query: Graph's contacts take no search, so they are read a
/// page at a time, at most `CONTACTS_SCANNED_MAX`, and matched here.
pub fn contacts(a: &Value, get: &mut Get) -> Result<Value, Failure> {
    let max = count(a, CONTACTS_DEFAULT, CONTACTS_MAX);
    let words = s(a, "query").trim().to_lowercase();
    let (size, read) = if words.is_empty() { (max, max) } else { (CONTACTS_PAGE_SIZE, CONTACTS_SCANNED_MAX) };
    let q = query(&[("$top", Some(size.to_string())), ("$select", Some(CONTACT_FIELDS.into())), ("$orderby", Some("displayName".into()))]);
    let found = collect(get, format!("{ME}/contacts{q}"), read, &[CONTACTS_READ])?;
    let shown: Vec<Value> = found.iter().map(contact).filter(|c| words.is_empty() || matches(c, &words)).take(max).collect();
    Ok(json!({ "contacts": shown }))
}

pub fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let maybe = json!({ "type": ["string", "null"] });
    let strs = json!({ "type": "array", "items": st });
    let find = obj(json!({ "query": st, "max": { "type": "integer" } }), &[]);
    let colleague = obj(json!({ "name": maybe, "email": maybe, "job_title": maybe }), &["name", "email", "job_title"]);
    let hours = obj(json!({ "days": strs, "start": maybe, "end": maybe, "time_zone": maybe }), &["days", "start", "end", "time_zone"]);
    let mut manager = colleague.clone();
    manager["type"] = json!(["object", "null"]);
    let mut working_hours = hours;
    working_hours["type"] = json!(["object", "null"]);
    let me = obj(
        json!({
            "name": maybe, "email": maybe, "job_title": maybe, "department": maybe, "company": maybe, "office": maybe, "preferred_language": maybe,
            "manager": manager, "direct_reports": { "type": "array", "items": colleague },
            "time_zone": maybe, "working_hours": working_hours, "language": maybe, "notes": strs,
        }),
        &["name", "email", "job_title", "department", "company", "manager", "direct_reports", "time_zone", "working_hours", "language", "notes"],
    );
    let person = obj(json!({ "name": maybe, "emails": strs, "job_title": maybe, "department": maybe, "company": maybe }), &["name", "emails"]);
    let contact = obj(json!({ "name": maybe, "emails": strs, "company": maybe, "job_title": maybe, "phones": strs }), &["name", "emails"]);
    vec![
        Tool {
            name: "get_profile",
            description: "Read who the person is: their name, address, job title, department, company and office, their manager and direct reports, and their mailbox's time zone, working hours and language.",
            input: obj(json!({}), &[]),
            output: me,
            run: get_profile,
        },
        Tool {
            name: "list_people",
            description: "List the people the person works with most, most first, as Outlook ranks them from their mail, meetings and organisation: names, addresses, job titles, departments and companies. With `query`, the ones whose name or address matches. `max` is at most 100.",
            input: find.clone(),
            output: obj(json!({ "people": { "type": "array", "items": person } }), &["people"]),
            run: list_people,
        },
        Tool {
            name: "list_contacts",
            description: "List the person's Outlook contacts by name: names, addresses, company, job title and phone numbers. With `query`, the ones whose name, address or company holds it. `max` is at most 500.",
            input: find,
            output: obj(json!({ "contacts": { "type": "array", "items": contact } }), &["contacts"]),
            run: list_contacts,
        },
    ]
}

#[cfg(test)]
#[path = "../../../tests/brokered-outlook/profile.rs"]
mod tests;
