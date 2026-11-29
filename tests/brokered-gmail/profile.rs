//! Gmail's profile, contacts and directory tools (`brokered/gmail/src/profile.rs`)
//! against a stand-in for Google's People API and Gmail's settings: what
//! each reads and asks, what it answers, and what it says when the sign-in
//! is from before it was asked for or the account has no directory.

use super::*;
use magnus_brokered_kit::schema;

fn ok(body: Value) -> Response {
    Response { status: 200, head: "HTTP/1.1 200 OK\r\n".into(), body: body.to_string().into_bytes() }
}

fn refused(status: u16, head: &str, body: Value) -> Response {
    Response { status, head: format!("HTTP/1.1 {status} X\r\n{head}"), body: body.to_string().into_bytes() }
}

/// Google's answer to a token without the access a call needs.
fn no_scope() -> Response {
    let challenge = "WWW-Authenticate: Bearer realm=\"https://accounts.google.com/\", error=\"insufficient_scope\", scope=\"https://www.googleapis.com/auth/contacts https://www.googleapis.com/auth/contacts.readonly https://www.googleapis.com/auth/directory.readonly https://www.googleapis.com/auth/userinfo.profile\"\r\n";
    refused(
        403,
        challenge,
        json!({ "error": { "code": 403, "message": "Request had insufficient authentication scopes.", "status": "PERMISSION_DENIED", "details": [{ "reason": "ACCESS_TOKEN_SCOPE_INSUFFICIENT" }] } }),
    )
}

/// The requests a stand-in was asked, in order.
type Asked = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

/// A stand-in Google: `route` answers each request, and every one asked is kept.
fn google(route: impl Fn(&str, &str) -> Response) -> (impl FnMut(&str, &str) -> Result<Response, Failure>, Asked) {
    let asked = Asked::default();
    let kept = asked.clone();
    (
        move |host: &str, path: &str| {
            kept.borrow_mut().push(format!("{host}{path}"));
            Ok(route(host, path))
        },
        asked,
    )
}

fn tool(name: &str) -> Tool {
    super::tools().into_iter().find(|t| t.name == name).unwrap()
}

fn send_as() -> Value {
    json!({ "sendAs": [
        { "sendAsEmail": "alias@example.com", "displayName": "Ann (alias)", "isPrimary": false },
        { "sendAsEmail": "ann@example.com", "displayName": "Ann Lee", "isPrimary": true, "signature": "<div>Ann Lee<br>Head of Operations&nbsp;&amp; Finance</div><div><br></div><div><a href=\"https://example.com\">Example Ltd</a></div>" },
    ] })
}

fn me() -> Value {
    json!({
        "resourceName": "people/1",
        "names": [{ "displayName": "Ann Lee", "metadata": { "primary": true } }],
        "photos": [{ "url": "https://lh3.googleusercontent.com/a/ann", "default": false }],
        "organizations": [{ "name": "Example Ltd", "title": "Head of Operations", "department": "Operations", "metadata": { "primary": true } }],
        "phoneNumbers": [{ "value": "+44 20 7946 0000" }],
        "locales": [{ "value": "en-GB" }],
        "emailAddresses": [{ "value": "ann@example.com" }],
    })
}

/// The profile is the person's name, sending address and name, photo,
/// organizations, phones, language and signature as plain text, read from
/// their Google profile and Gmail's send-as settings.
#[test]
fn the_profile_is_read_from_google_and_gmail_settings() {
    let (mut get, asked) = google(|host, path| match (host, path) {
        ("gmail.googleapis.com", "/gmail/v1/users/me/settings/sendAs") => ok(send_as()),
        ("people.googleapis.com", p) if p.starts_with("/v1/people/me?personFields=") => ok(me()),
        other => panic!("asked {other:?}"),
    });
    let v = profile(&mut get).unwrap();
    assert_eq!(
        v,
        json!({
            "name": "Ann Lee", "email": "ann@example.com", "display_name": "Ann Lee", "photo_url": "https://lh3.googleusercontent.com/a/ann",
            "organizations": [{ "name": "Example Ltd", "title": "Head of Operations", "department": "Operations" }],
            "phones": ["+44 20 7946 0000"], "locale": "en-GB",
            "signature": "Ann Lee\nHead of Operations & Finance\n\nExample Ltd",
        })
    );
    assert_eq!(schema::check(&tool("get_profile").output, &v), Ok(()));
    let asked = asked.borrow();
    assert_eq!(asked[1], "people.googleapis.com/v1/people/me?personFields=names,photos,organizations,phoneNumbers,locales,emailAddresses");
    assert_eq!(asked.len(), 2, "{asked:?}");
}

/// With no language on the profile, Gmail's own is the person's; Google's
/// placeholder photo is no photo.
#[test]
fn without_a_profile_language_gmail_s_is_used() {
    let (mut get, _) = google(|host, path| match (host, path) {
        (_, "/gmail/v1/users/me/settings/sendAs") => ok(json!({ "sendAs": [{ "sendAsEmail": "bo@gmail.com", "isPrimary": true }] })),
        (_, "/gmail/v1/users/me/settings/language") => ok(json!({ "displayLanguage": "fr" })),
        _ => ok(json!({ "names": [{ "displayName": "Bo" }], "photos": [{ "url": "https://x/default", "default": true }] })),
    });
    let v = profile(&mut get).unwrap();
    assert_eq!((v["locale"].as_str(), v["photo_url"].is_null(), v["signature"].as_str(), v["display_name"].is_null()), (Some("fr"), true, Some(""), true));
    assert_eq!(schema::check(&tool("get_profile").output, &v), Ok(()));
}

/// A Gmail sign-in from before these tools were asked for has no access to
/// the profile, contacts or directory: each says so in one plain sentence,
/// never Google's 403, and asks for the access it needs, which the server
/// keeps so the person sees that Gmail needs more access.
#[test]
fn a_sign_in_without_the_new_access_is_told_to_reconnect() {
    let (mut get, _) = google(|host, _| if host == "gmail.googleapis.com" { ok(send_as()) } else { no_scope() });
    let wants = |f: Failure| match f {
        Failure::NeedsScope(t, s) => (t, s),
        other => panic!("{other:?}"),
    };
    let (said, scopes) = wants(profile(&mut get).unwrap_err());
    assert_eq!(said, "Reconnect Gmail in Apps to let Magnus read your profile and contacts.");
    assert_eq!(scopes, [PROFILE, ORGANIZATION, PHONES]);
    let (said, scopes) = wants(contacts(&json!({}), &mut get).unwrap_err());
    assert_eq!((said.as_str(), scopes), (RECONNECT, vec![CONTACTS.to_string(), OTHER_CONTACTS.to_string()]));
    let (said, scopes) = wants(directory(&json!({ "query": "bo" }), &mut get).unwrap_err());
    assert_eq!((said.as_str(), scopes), (RECONNECT, vec![DIRECTORY.to_string()]));
    // Every scope it asks for is one the catalog entry asks for, so the
    // server keeps it and a reconnect asks for it.
    let m: toml::Table = include_str!("../../catalog/google-gmail.toml").parse().unwrap();
    let catalog: Vec<&str> = m["scopes"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    for s in [PROFILE, ORGANIZATION, PHONES, CONTACTS, OTHER_CONTACTS, DIRECTORY] {
        assert!(catalog.contains(&s), "{s} is not in catalog/google-gmail.toml");
    }
    let hosts: Vec<&str> = m["hosts"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(hosts, ["gmail.googleapis.com", "people.googleapis.com"]);
}

/// A personal Google account has no company directory: Google refuses it
/// as a failed precondition, and the tool answers an empty list and why.
#[test]
fn a_personal_account_has_an_empty_directory() {
    let personal =
        json!({ "error": { "code": 400, "message": "Must be a G Suite domain user.", "status": "FAILED_PRECONDITION", "errors": [{ "reason": "failedPrecondition" }] } });
    let (mut get, _) = google(move |_, _| refused(400, "", personal.clone()));
    let v = directory(&json!({}), &mut get).unwrap();
    assert_eq!(v, json!({ "people": [], "note": "This is a personal Google account, so it has no company directory." }));
    assert_eq!(schema::check(&tool("list_directory").output, &v), Ok(()));
    // Any other refusal is still said as one.
    let (mut get, _) = google(|_, _| refused(400, "", json!({ "error": { "code": 400, "message": "Invalid readMask", "status": "INVALID_ARGUMENT" } })));
    assert!(matches!(directory(&json!({}), &mut get), Err(Failure::NotDone(_))));
}

/// A Workspace directory is read page by page, each page asked the same
/// size, as Google requires of a paged call; a query searches it.
#[test]
fn a_workspace_directory_lists_its_people() {
    let (mut get, asked) = google(|_, path| {
        let one = |n: &str| json!({ "names": [{ "displayName": n }], "emailAddresses": [{ "value": format!("{}@example.com", n.to_lowercase()) }], "organizations": [{ "title": "Buyer", "department": "Purchasing" }] });
        if path.contains("pageToken=p2") {
            ok(json!({ "people": [one("Cy")] }))
        } else {
            ok(json!({ "people": [one("Al"), one("Bo")], "nextPageToken": "p2" }))
        }
    });
    let v = directory(&json!({ "max": 3 }), &mut get).unwrap();
    let names: Vec<&str> = v["people"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Al", "Bo", "Cy"]);
    assert_eq!((v["people"][0]["title"].as_str(), v["people"][0]["department"].as_str(), v["note"].is_null()), (Some("Buyer"), Some("Purchasing"), true));
    assert_eq!(schema::check(&tool("list_directory").output, &v), Ok(()));
    assert_eq!(
        *asked.borrow(),
        [
            "people.googleapis.com/v1/people:listDirectoryPeople?sources=DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE&readMask=names,emailAddresses,organizations&pageSize=3",
            "people.googleapis.com/v1/people:listDirectoryPeople?sources=DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE&readMask=names,emailAddresses,organizations&pageSize=3&pageToken=p2",
        ]
    );
    let (mut get, asked) = google(|_, _| ok(json!({ "people": [] })));
    directory(&json!({ "query": "ann lee" }), &mut get).unwrap();
    assert!(asked.borrow()[0].starts_with("people.googleapis.com/v1/people:searchDirectoryPeople?query=ann%20lee&sources=DIRECTORY_SOURCE_TYPE_DOMAIN_PROFILE&"));
}

/// Contacts come first, then Other contacts, each marked; `max` bounds the
/// whole list and is capped.
#[test]
fn contacts_then_other_contacts_up_to_max() {
    let (mut get, asked) = google(|_, path| {
        if path.starts_with("/v1/people/me/connections") {
            ok(
                json!({ "connections": [{ "names": [{ "displayName": "Al" }], "emailAddresses": [{ "value": "al@example.com" }], "organizations": [{ "name": "Acme", "title": "CFO" }], "phoneNumbers": [{ "value": "+1 555 0100" }] }] }),
            )
        } else {
            ok(
                json!({ "otherContacts": [{ "emailAddresses": [{ "value": "noreply@shop.example" }] }, { "names": [{ "displayName": "Bo" }], "emailAddresses": [{ "value": "bo@example.com" }] }] }),
            )
        }
    });
    let v = contacts(&json!({ "max": 2 }), &mut get).unwrap();
    assert_eq!(
        v,
        json!({ "contacts": [
            { "name": "Al", "emails": ["al@example.com"], "organization": "Acme", "title": "CFO", "department": null, "phones": ["+1 555 0100"], "source": "contacts" },
            { "name": null, "emails": ["noreply@shop.example"], "organization": null, "title": null, "department": null, "phones": [], "source": "other_contacts" },
        ] })
    );
    assert_eq!(schema::check(&tool("list_contacts").output, &v), Ok(()));
    assert_eq!(
        *asked.borrow(),
        [
            "people.googleapis.com/v1/people/me/connections?personFields=names,emailAddresses,organizations,phoneNumbers&sortOrder=LAST_MODIFIED_DESCENDING&pageSize=2",
            "people.googleapis.com/v1/otherContacts?readMask=names,emailAddresses&pageSize=1",
        ]
    );
    let (mut get, asked) = google(|_, _| ok(json!({ "connections": [] })));
    contacts(&json!({ "max": 100000 }), &mut get).unwrap();
    assert!(asked.borrow()[0].ends_with(&format!("&pageSize={CONTACTS_MAX}")));
}

/// A query searches contacts and Other contacts, each after the empty
/// search Google asks for first.
#[test]
fn a_contact_query_searches_both() {
    let (mut get, asked) = google(|_, path| {
        if path.contains("query=&") {
            ok(json!({}))
        } else if path.starts_with("/v1/people:searchContacts") {
            ok(json!({ "results": [{ "person": { "names": [{ "displayName": "Ann" }], "emailAddresses": [{ "value": "ann@example.com" }] } }] }))
        } else {
            ok(json!({ "results": [{ "person": { "emailAddresses": [{ "value": "ann.lee@other.example" }] } }] }))
        }
    });
    let v = contacts(&json!({ "query": "ann" }), &mut get).unwrap();
    let sources: Vec<&str> = v["contacts"].as_array().unwrap().iter().map(|c| c["source"].as_str().unwrap()).collect();
    assert_eq!(sources, ["contacts", "other_contacts"]);
    let asked = asked.borrow();
    assert_eq!(asked.len(), 4);
    assert!(asked[0].contains("people:searchContacts?query=&") && asked[1].contains("people:searchContacts?query=ann&") && asked[1].ends_with("&pageSize=30"), "{asked:?}");
    assert!(asked[2].contains("otherContacts:search?query=&") && asked[3].contains("otherContacts:search?query=ann&"), "{asked:?}");
}

/// A signature reads as its text: tags gone, a line for each break or
/// block, entities read, blank lines not doubled.
#[test]
fn a_signature_is_read_as_plain_text() {
    assert_eq!(plain_text(""), "");
    assert_eq!(plain_text("Ann"), "Ann");
    assert_eq!(plain_text("<p>Ann&nbsp;Lee</p><p></p><p></p><p>&lt;CEO&gt; &quot;Acme&quot; &#39;24</p>"), "Ann Lee\n\n<CEO> \"Acme\" '24");
    assert_eq!(plain_text("<div dir=\"ltr\"><b>Bo</b><br/>Sales<BR>  </div>"), "Bo\nSales");
}
