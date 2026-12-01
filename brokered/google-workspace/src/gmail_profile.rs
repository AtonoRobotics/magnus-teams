//! Who the person is and who they work with, so Magnus can know them
//! (onboarding discovery reads these; owner, 2026-11-29: "use the Google
//! profile and contacts too"): their Google profile from the People API
//! (`people.googleapis.com`), the name and signature they send as from
//! Gmail's settings, their contacts and "Other contacts", and their
//! company's directory when the account is a Google Workspace one. Each is
//! a read. A sign-in from before these were asked for lacks their access:
//! the tool says so in one plain sentence, with the access it wants, so the
//! server shows the person that Gmail needs more access
//! (decisions/2026-11-29-connector-profile-contacts.md).

use magnus_brokered_google::Api;
use magnus_brokered_kit::{exchange, https, Failure, Response, Tool};
use serde_json::{json, Value};

/// Names and photos (`people.get`: "userinfo.profile").
pub const PROFILE: &str = "https://www.googleapis.com/auth/userinfo.profile";
/// Job, department and company ("See your education, work history and org info").
pub const ORGANIZATION: &str = "https://www.googleapis.com/auth/user.organization.read";
/// Phone numbers ("See and download your personal phone numbers").
pub const PHONES: &str = "https://www.googleapis.com/auth/user.phonenumbers.read";
/// Contacts (`people.connections.list`, `people.searchContacts`).
pub const CONTACTS: &str = "https://www.googleapis.com/auth/contacts.readonly";
/// "Other contacts" (`otherContacts.list`, `otherContacts.search`).
pub const OTHER_CONTACTS: &str = "https://www.googleapis.com/auth/contacts.other.readonly";
/// The company's directory (`people.listDirectoryPeople`, `people.searchDirectoryPeople`).
pub const DIRECTORY: &str = "https://www.googleapis.com/auth/directory.readonly";

const PEOPLE: Api = Api { host: "people.googleapis.com", base: "/v1", name: "Google People", scope: PROFILE };

/// What a tool here says when the sign-in lacks the access it needs.
pub const RECONNECT: &str = "Reconnect Gmail in Apps to let Magnus read your profile and contacts.";
/// What `list_directory` says of a personal Google account.
pub const NO_DIRECTORY: &str = "This is a personal Google account, so it has no company directory.";

/// The contacts one call lists when it names no `max`, and the most it may name.
pub const CONTACTS_DEFAULT: u64 = 100;
pub const CONTACTS_MAX: u64 = 500;
/// The people of the directory one call lists when it names no `max`, and the most.
pub const DIRECTORY_DEFAULT: u64 = 100;
pub const DIRECTORY_MAX: u64 = 500;
/// The most pages one list reads, whatever each holds.
const PAGES_MAX: usize = 10;
/// The most results one of Google's contact searches gives ("Values
/// greater than 30 will be capped to 30").
const SEARCH_RESULTS_MAX: u64 = 30;

const ME_FIELDS: &str = "names,photos,organizations,phoneNumbers,locales,emailAddresses";
const CONTACT_FIELDS: &str = "names,emailAddresses,organizations,phoneNumbers";
const OTHER_FIELDS: &str = "names,emailAddresses";
const DIRECTORY_FIELDS: &str = "names,emailAddresses,organizations";
const DOMAIN_PROFILE: &str = "DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE";

/// One GET as the person to one of Google's hosts: its answer as it came.
pub type Get<'a> = dyn FnMut(&str, &str) -> Result<Response, Failure> + 'a;

fn live(token: &str) -> impl FnMut(&str, &str) -> Result<Response, Failure> + '_ {
    move |host: &str, path: &str| {
        let s = https(&format!("{host}:443")).map_err(|e| format!("{e}. Nothing was changed."))?;
        exchange(s, "GET", host, path, token, None).map_err(Failure::NotDone)
    }
}

/// A want of access said as the one thing to do, asking for `wants`.
pub fn reconnect(f: Failure, wants: &[&str]) -> Failure {
    match f {
        Failure::NeedsScope(..) => Failure::NeedsScope(RECONNECT.into(), wants.iter().map(|s| s.to_string()).collect()),
        other => other,
    }
}

/// A People answer as JSON, or what its refusal means.
fn answer(r: &Response, wants: &[&str]) -> Result<Value, Failure> {
    if r.status >= 400 {
        return Err(reconnect(PEOPLE.explain(r, false), wants));
    }
    PEOPLE.json(&r.body, false)
}

fn people(get: &mut Get, path: &str, wants: &[&str]) -> Result<Value, Failure> {
    answer(&get(PEOPLE.host, &format!("{}{path}", PEOPLE.base))?, wants)
}

/// One of the person's Gmail settings.
fn setting(get: &mut Get, path: &str) -> Result<Value, Failure> {
    let r = get(crate::gmail::HOST, &format!("/gmail/v1/users/me/settings{path}"))?;
    if r.status >= 400 {
        return Err(reconnect(crate::gmail::explain(&r, false), &[crate::gmail::SCOPE]));
    }
    crate::gmail::read_body(&r.body, false)
}

/// The entry of a People list the person marked primary, else its first.
fn first(v: &Value) -> Option<&Value> {
    let a = v.as_array()?;
    a.iter().find(|x| x["metadata"]["primary"] == true).or_else(|| a.first())
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// Each entry's `value` (an address, a phone number).
fn values(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| text(&x["value"])).collect()
}

fn organization(o: &Value) -> Value {
    json!({ "name": text(&o["name"]), "title": text(&o["title"]), "department": text(&o["department"]) })
}

/// A person as Magnus reads them: name, addresses, where they work, phones.
fn person(p: &Value) -> Value {
    let org = first(&p["organizations"]);
    json!({
        "name": first(&p["names"]).and_then(|n| text(&n["displayName"])),
        "emails": values(&p["emailAddresses"]),
        "organization": org.and_then(|o| text(&o["name"])),
        "title": org.and_then(|o| text(&o["title"])),
        "department": org.and_then(|o| text(&o["department"])),
        "phones": values(&p["phoneNumbers"]),
    })
}

/// A signature as plain text: its tags gone, a line for each break or
/// block, its entities read, and no runs of blank lines.
pub fn plain_text(html: &str) -> String {
    let (mut out, mut tag, mut in_tag) = (String::new(), String::new(), false);
    for c in html.chars() {
        match (in_tag, c) {
            (false, '<') => {
                in_tag = true;
                tag.clear();
            }
            (true, '>') => {
                in_tag = false;
                let name = tag.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or_default().to_ascii_lowercase();
                if matches!(name.as_str(), "br" | "p" | "div" | "li" | "tr" | "table") {
                    out.push('\n');
                }
            }
            (true, c) => tag.push(c),
            (false, c) => out.push(c),
        }
    }
    let read = out.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&amp;", "&");
    let mut lines: Vec<&str> = vec![];
    for l in read.lines().map(|l| l.trim_matches(|c: char| c.is_whitespace() || c == '\u{a0}')) {
        if !l.is_empty() || lines.last().is_some_and(|p| !p.is_empty()) {
            lines.push(l);
        }
    }
    while lines.last() == Some(&"") {
        lines.pop();
    }
    lines.join("\n")
}

/// How many a call asks for: its `max`, else the default, never past the cap.
fn count(a: &Value, default: u64, cap: u64) -> usize {
    a["max"].as_u64().unwrap_or(default).clamp(1, cap) as usize
}

/// A list's pages, each the same size as Google asks of a paged call, until
/// `max` are found, the list ends, or `PAGES_MAX` pages are read.
fn pages(fetch: &mut dyn FnMut(&str) -> Result<Value, Failure>, first: &str, key: &str, max: usize, found: &mut Vec<Value>) -> Result<(), Failure> {
    let mut token: Option<String> = None;
    for _ in 0..PAGES_MAX {
        let next = token.as_deref().map(|t| format!("&pageToken={}", crate::gmail::enc(t))).unwrap_or_default();
        let r = fetch(&format!("{first}&pageSize={max}{next}"))?;
        found.extend(r[key].as_array().into_iter().flatten().cloned());
        token = text(&r["nextPageToken"]);
        if token.is_none() || found.len() >= max {
            break;
        }
    }
    found.truncate(max);
    Ok(())
}

fn get_profile(_: &Value, t: &str) -> Result<Value, Failure> {
    profile(&mut live(t))
}

/// The person as their Google profile and Gmail's settings say: the
/// address and signature they send with, their name, photo, organizations,
/// phones and language.
pub fn profile(get: &mut Get) -> Result<Value, Failure> {
    let send_as = setting(get, "/sendAs")?;
    let primary = send_as["sendAs"].as_array().into_iter().flatten().find(|s| s["isPrimary"] == true).cloned().unwrap_or(Value::Null);
    let me = people(get, &format!("/people/me?personFields={ME_FIELDS}"), &[PROFILE, ORGANIZATION, PHONES])?;
    // Google's placeholder is no photo of them.
    let photo = first(&me["photos"]).filter(|p| p["default"] != true).and_then(|p| text(&p["url"]));
    let locale = match first(&me["locales"]).and_then(|l| text(&l["value"])) {
        Some(l) => Some(l),
        None => setting(get, "/language").ok().and_then(|l| text(&l["displayLanguage"])),
    };
    Ok(json!({
        "name": first(&me["names"]).and_then(|n| text(&n["displayName"])).or_else(|| text(&primary["displayName"])),
        "email": text(&primary["sendAsEmail"]).or_else(|| values(&me["emailAddresses"]).into_iter().next()),
        "display_name": text(&primary["displayName"]),
        "photo_url": photo,
        "organizations": me["organizations"].as_array().into_iter().flatten().map(organization).collect::<Vec<_>>(),
        "phones": values(&me["phoneNumbers"]),
        "locale": locale,
        "signature": plain_text(primary["signature"].as_str().unwrap_or_default()),
    }))
}

fn list_contacts(a: &Value, t: &str) -> Result<Value, Failure> {
    contacts(a, &mut live(t))
}

/// The person's contacts, then their "Other contacts" (the people Gmail
/// saved from their mail), each marked with which; with a query, those
/// whose name, address, phone or company starts with it.
pub fn contacts(a: &Value, get: &mut Get) -> Result<Value, Failure> {
    let max = count(a, CONTACTS_DEFAULT, CONTACTS_MAX);
    let wants = [CONTACTS, OTHER_CONTACTS];
    let q = crate::gmail::s(a, "query").trim().to_string();
    let (mut saved, mut other) = (vec![], vec![]);
    if q.is_empty() {
        let mut fetch = |path: &str| people(get, path, &wants);
        pages(&mut fetch, &format!("/people/me/connections?personFields={CONTACT_FIELDS}&sortOrder=LAST_MODIFIED_DESCENDING"), "connections", max, &mut saved)?;
        if saved.len() < max {
            pages(&mut fetch, &format!("/otherContacts?readMask={OTHER_FIELDS}"), "otherContacts", max - saved.len(), &mut other)?;
        }
    } else {
        let n = SEARCH_RESULTS_MAX.min(max as u64);
        // Google asks for a search with no words first, to bring its index
        // up to date ("clients should send a warmup request with an empty query").
        people(get, &format!("/people:searchContacts?query=&readMask={CONTACT_FIELDS}"), &wants)?;
        let r = people(get, &format!("/people:searchContacts?query={}&readMask={CONTACT_FIELDS}&pageSize={n}", crate::gmail::enc(&q)), &wants)?;
        saved.extend(r["results"].as_array().into_iter().flatten().map(|x| x["person"].clone()));
        people(get, &format!("/otherContacts:search?query=&readMask={OTHER_FIELDS}"), &wants)?;
        let r = people(get, &format!("/otherContacts:search?query={}&readMask={OTHER_FIELDS}&pageSize={n}", crate::gmail::enc(&q)), &wants)?;
        other.extend(r["results"].as_array().into_iter().flatten().map(|x| x["person"].clone()));
    }
    let marked = |p: &Value, source: &str| {
        let mut v = person(p);
        v["source"] = json!(source);
        v
    };
    let all: Vec<Value> = saved.iter().map(|p| marked(p, "contacts")).chain(other.iter().map(|p| marked(p, "other_contacts"))).take(max).collect();
    Ok(json!({ "contacts": all }))
}

fn list_directory(a: &Value, t: &str) -> Result<Value, Failure> {
    directory(a, &mut live(t))
}

/// Google's refusal of a directory to an account outside Google Workspace
/// (400 FAILED_PRECONDITION, "Must be a G Suite domain user").
fn no_directory(r: &Response) -> bool {
    let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
    let reason = v["error"]["errors"][0]["reason"].as_str().unwrap_or_default();
    r.status == 400 && (v["error"]["status"] == "FAILED_PRECONDITION" || reason.eq_ignore_ascii_case("failedPrecondition"))
}

/// The people of the person's Google Workspace directory, or those whose
/// name or address starts with the query. A personal account has none.
pub fn directory(a: &Value, get: &mut Get) -> Result<Value, Failure> {
    let max = count(a, DIRECTORY_DEFAULT, DIRECTORY_MAX);
    let q = crate::gmail::s(a, "query").trim().to_string();
    let first = if q.is_empty() {
        format!("/people:listDirectoryPeople?sources={DOMAIN_PROFILE}&readMask={DIRECTORY_FIELDS}")
    } else {
        format!("/people:searchDirectoryPeople?query={}&sources={DOMAIN_PROFILE}&readMask={DIRECTORY_FIELDS}", crate::gmail::enc(&q))
    };
    let mut personal = false;
    let mut found = vec![];
    let mut fetch = |path: &str| -> Result<Value, Failure> {
        let r = get(PEOPLE.host, &format!("{}{path}", PEOPLE.base))?;
        if no_directory(&r) {
            personal = true;
            return Ok(json!({}));
        }
        answer(&r, &[DIRECTORY])
    };
    pages(&mut fetch, &first, "people", max, &mut found)?;
    if personal {
        return Ok(json!({ "people": [], "note": NO_DIRECTORY }));
    }
    Ok(json!({ "people": found.iter().map(person).collect::<Vec<_>>(), "note": null }))
}

pub(crate) fn tools() -> Vec<Tool> {
    let st = json!({ "type": "string" });
    let maybe = json!({ "type": ["string", "null"] });
    let strs = json!({ "type": "array", "items": { "type": "string" } });
    let find = crate::gmail::obj(json!({ "query": st, "max": { "type": "integer" } }), &[]);
    let who = json!({ "name": maybe, "emails": strs, "organization": maybe, "title": maybe, "department": maybe, "phones": strs });
    let mut contact = who.clone();
    contact["source"] = json!({ "enum": ["contacts", "other_contacts"] });
    let org = crate::gmail::obj(json!({ "name": maybe, "title": maybe, "department": maybe }), &["name", "title", "department"]);
    let me = crate::gmail::obj(
        json!({ "name": maybe, "email": maybe, "display_name": maybe, "photo_url": maybe, "organizations": { "type": "array", "items": org }, "phones": strs, "locale": maybe, "signature": st }),
        &["name", "email", "display_name", "photo_url", "organizations", "phones", "locale", "signature"],
    );
    let listed = |key: &str, item: Value, extra: Value| {
        let mut props = json!({ key: { "type": "array", "items": crate::gmail::obj(item, &["name", "emails"]) } });
        if let (Some(p), Some(e)) = (props.as_object_mut(), extra.as_object()) {
            p.extend(e.clone());
        }
        crate::gmail::obj(props, &[key])
    };
    vec![
        Tool {
            name: "gmail_get_profile",
            description: "Read who the person is: their name, the address and name they send as, photo, job and company, phone numbers, language and email signature (as plain text), from their Google profile and Gmail's settings.",
            input: crate::gmail::obj(json!({}), &[]),
            output: me,
            run: get_profile,
        },
        Tool {
            name: "gmail_list_contacts",
            description: "List the person's contacts, then the people Gmail saved from their mail (Other contacts): names, addresses, company, job and phone numbers. With `query`, the ones whose name, address, phone or company starts with it. `max` is at most 500.",
            input: find.clone(),
            output: listed("contacts", contact, json!({})),
            run: list_contacts,
        },
        Tool {
            name: "gmail_list_directory",
            description: "List the people in the person's company directory (Google Workspace): names, addresses, job titles and departments. With `query`, the ones whose name or address starts with it. `max` is at most 500. A personal Google account has no directory: the list is empty and `note` says so.",
            input: find,
            output: listed("people", who, json!({ "note": maybe })),
            run: list_directory,
        },
    ]
}
