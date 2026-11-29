//! Outlook's profile, people and contacts tools (`brokered/outlook/src/profile.rs`)
//! against a stand-in for Microsoft Graph: what each reads and asks, what
//! it answers, a manager Graph has none of, and what each says when the
//! sign-in is from before it was asked for.

use super::*;
use magnus_brokered_kit::schema;

fn ok(body: Value) -> Response {
    Response { status: 200, head: "HTTP/1.1 200 OK\r\n".into(), body: body.to_string().into_bytes() }
}

fn refused(status: u16, body: Value) -> Response {
    Response { status, head: format!("HTTP/1.1 {status} X\r\n"), body: body.to_string().into_bytes() }
}

/// Graph's answer to a token without the access a call needs.
fn denied() -> Response {
    refused(403, json!({ "error": { "code": "ErrorAccessDenied", "message": "Access is denied. Check credentials and try again." } }))
}

/// The requests a stand-in was asked, in order.
type Asked = std::rc::Rc<std::cell::RefCell<Vec<String>>>;

/// A stand-in Graph: `route` answers each path, and every one asked is kept.
fn graph(route: impl Fn(&str) -> Response) -> (impl FnMut(&str) -> Result<Response, Failure>, Asked) {
    let asked = Asked::default();
    let kept = asked.clone();
    (
        move |path: &str| {
            kept.borrow_mut().push(path.to_string());
            Ok(route(path))
        },
        asked,
    )
}

fn tool(name: &str) -> Tool {
    super::tools().into_iter().find(|t| t.name == name).unwrap()
}

fn me() -> Value {
    json!({ "displayName": "Ann Lee", "mail": "ann@contoso.com", "userPrincipalName": "ann@contoso.onmicrosoft.com", "jobTitle": "Head of Operations", "department": "Operations", "companyName": "Contoso", "officeLocation": "London", "preferredLanguage": "en-GB" })
}

fn settings() -> Value {
    json!({ "timeZone": "GMT Standard Time", "language": { "locale": "en-GB", "displayName": "English (United Kingdom)" },
        "workingHours": { "daysOfWeek": ["monday", "tuesday", "wednesday", "thursday", "friday"], "startTime": "08:30:00.0000000", "endTime": "17:00:00.0000000", "timeZone": { "name": "GMT Standard Time" } } })
}

fn org(path: &str) -> Response {
    match path.split('?').next().unwrap() {
        "/v1.0/me" => ok(me()),
        "/v1.0/me/mailboxSettings" => ok(settings()),
        "/v1.0/me/manager" => ok(json!({ "@odata.type": "#microsoft.graph.user", "displayName": "Bo Chen", "mail": "bo@contoso.com", "jobTitle": "COO" })),
        "/v1.0/me/directReports" => ok(json!({ "value": [{ "@odata.type": "#microsoft.graph.user", "displayName": "Cy Diaz", "mail": "cy@contoso.com", "jobTitle": null }] })),
        other => panic!("asked {other}"),
    }
}

/// The profile is the person's own, their manager and direct reports, and
/// their mailbox's time zone, working hours and language.
#[test]
fn the_profile_is_the_person_their_manager_reports_and_hours() {
    let (mut get, asked) = graph(org);
    let v = profile(&mut get).unwrap();
    assert_eq!(
        v,
        json!({
            "name": "Ann Lee", "email": "ann@contoso.com", "job_title": "Head of Operations", "department": "Operations", "company": "Contoso", "office": "London", "preferred_language": "en-GB",
            "manager": { "name": "Bo Chen", "email": "bo@contoso.com", "job_title": "COO" },
            "direct_reports": [{ "name": "Cy Diaz", "email": "cy@contoso.com", "job_title": null }],
            "time_zone": "GMT Standard Time",
            "working_hours": { "days": ["monday", "tuesday", "wednesday", "thursday", "friday"], "start": "08:30:00.0000000", "end": "17:00:00.0000000", "time_zone": "GMT Standard Time" },
            "language": "en-GB", "notes": [],
        })
    );
    assert_eq!(schema::check(&tool("get_profile").output, &v), Ok(()));
    let asked = asked.borrow();
    assert_eq!(asked[0], "/v1.0/me?$select=displayName%2Cmail%2CuserPrincipalName%2CjobTitle%2Cdepartment%2CcompanyName%2CofficeLocation%2CpreferredLanguage");
    assert!(asked[3].starts_with("/v1.0/me/directReports?") && asked[3].ends_with("&$top=100"), "{asked:?}");
}

/// Graph answers 404 for a person with no manager: the profile names none
/// and is still the person's, with no note. A manager or reports Graph
/// refuses otherwise (a personal account has neither) leave a note.
#[test]
fn a_manager_graph_has_none_of_is_null() {
    let none = json!({ "error": { "code": "Request_ResourceNotFound", "message": "Resource 'manager' does not exist or one of its queried reference-property objects are not present." } });
    let (mut get, _) = graph(move |path| if path.starts_with("/v1.0/me/manager") { refused(404, none.clone()) } else { org(path) });
    let v = profile(&mut get).unwrap();
    assert!(v["manager"].is_null(), "{v}");
    assert_eq!((v["name"].as_str(), v["notes"].clone(), v["direct_reports"][0]["name"].as_str()), (Some("Ann Lee"), json!([]), Some("Cy Diaz")));
    assert_eq!(schema::check(&tool("get_profile").output, &v), Ok(()));

    let personal = json!({ "error": { "code": "Request_BadRequest", "message": "Not supported for this account." } });
    let (mut get, _) =
        graph(move |path| if path.starts_with("/v1.0/me/manager") || path.starts_with("/v1.0/me/directReports") { refused(400, personal.clone()) } else { org(path) });
    let v = profile(&mut get).unwrap();
    assert!(v["manager"].is_null() && v["direct_reports"] == json!([]));
    assert_eq!(v["notes"].as_array().map(Vec::len), Some(2));
    assert_eq!(schema::check(&tool("get_profile").output, &v), Ok(()));
}

/// An Outlook sign-in from before these tools were asked for has no access
/// to the profile, people or contacts: each says so in one plain sentence,
/// never Graph's 403, and asks for the access it needs, which the server
/// keeps so the person sees that Outlook needs more access.
#[test]
fn a_sign_in_without_the_new_access_is_told_to_reconnect() {
    let (mut get, _) = graph(|_| denied());
    let wants = |f: Failure| match f {
        Failure::NeedsScope(t, s) => (t, s),
        other => panic!("{other:?}"),
    };
    let (said, scopes) = wants(profile(&mut get).unwrap_err());
    assert_eq!(said, "Reconnect Outlook in Apps to let Magnus read your profile and contacts.");
    assert_eq!(scopes, [USER_READ, USER_READ_BASIC_ALL, MAILBOX_SETTINGS_READ]);
    let (said, scopes) = wants(people(&json!({}), &mut get).unwrap_err());
    assert_eq!((said.as_str(), scopes), (RECONNECT, vec![PEOPLE_READ.to_string()]));
    let (said, scopes) = wants(contacts(&json!({ "query": "bo" }), &mut get).unwrap_err());
    assert_eq!((said.as_str(), scopes), (RECONNECT, vec![CONTACTS_READ.to_string()]));
    // Every scope it asks for is one the catalog entry asks for, so the
    // server keeps it and a reconnect asks for it.
    let m: toml::Table = include_str!("../../catalog/microsoft-outlook.toml").parse().unwrap();
    let catalog: Vec<&str> = m["scopes"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    for s in [USER_READ, USER_READ_BASIC_ALL, MAILBOX_SETTINGS_READ, PEOPLE_READ, CONTACTS_READ] {
        assert!(catalog.contains(&s), "{s} is not in catalog/microsoft-outlook.toml");
    }
}

/// The people the person works with most, as Graph ranks them, page by
/// page to `max`; a query is Graph's people search.
#[test]
fn the_people_worked_with_most_come_ranked() {
    let (mut get, asked) = graph(|path| {
        let one = |n: &str| json!({ "displayName": n, "scoredEmailAddresses": [{ "address": format!("{}@contoso.com", n.to_lowercase()), "relevanceScore": 8.0 }], "jobTitle": "Buyer", "department": null, "companyName": "Contoso" });
        if path.contains("skip=2") {
            ok(json!({ "value": [one("Cy"), one("Di")] }))
        } else {
            ok(json!({ "value": [one("Al"), one("Bo")], "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/people?$top=3&$skip=2" }))
        }
    });
    let v = people(&json!({ "max": 3 }), &mut get).unwrap();
    let names: Vec<&str> = v["people"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Al", "Bo", "Cy"]);
    assert_eq!(v["people"][0], json!({ "name": "Al", "emails": ["al@contoso.com"], "job_title": "Buyer", "department": null, "company": "Contoso" }));
    assert_eq!(schema::check(&tool("list_people").output, &v), Ok(()));
    assert_eq!(asked.borrow()[1], "/v1.0/me/people?$top=3&$skip=2");
    let (mut get, asked) = graph(|_| ok(json!({ "value": [] })));
    people(&json!({ "query": "ann \"lee\"", "max": 1000 }), &mut get).unwrap();
    assert_eq!(asked.borrow()[0], "/v1.0/me/people?$top=100&$select=displayName%2CscoredEmailAddresses%2CjobTitle%2Cdepartment%2CcompanyName&$search=%22ann%20lee%22");
    // A next page outside the person's own is never followed.
    let (mut get, _) = graph(|_| ok(json!({ "value": [{ "displayName": "Al" }], "@odata.nextLink": "https://graph.microsoft.com/v1.0/users/x/people" })));
    assert!(people(&json!({ "max": 5 }), &mut get).is_err());
}

/// Contacts come by name with their addresses, company, job and phones; a
/// query matches name, address or company, in any case, across pages.
#[test]
fn contacts_are_listed_and_matched() {
    let (mut get, asked) = graph(|path| {
        if path.contains("skip=") {
            ok(json!({ "value": [{ "displayName": "Bo Chen", "emailAddresses": [{ "address": "bo@fabrikam.com" }], "companyName": "Fabrikam" }] }))
        } else {
            ok(json!({ "value": [
                { "displayName": "Al Park", "emailAddresses": [{ "name": "Al", "address": "al@contoso.com" }], "companyName": "Contoso", "jobTitle": "CFO", "businessPhones": ["+1 555 0100"], "mobilePhone": "+1 555 0101", "homePhones": [] },
            ], "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/contacts?$top=100&$skip=100" }))
        }
    });
    let v = contacts(&json!({ "query": "FABRIKAM" }), &mut get).unwrap();
    assert_eq!(v, json!({ "contacts": [{ "name": "Bo Chen", "emails": ["bo@fabrikam.com"], "company": "Fabrikam", "job_title": null, "phones": [] }] }));
    assert_eq!(schema::check(&tool("list_contacts").output, &v), Ok(()));
    assert!(asked.borrow()[0].starts_with("/v1.0/me/contacts?$top=100&"), "{:?}", asked.borrow());
    let (mut get, asked) = graph(|_| ok(json!({ "value": [{ "displayName": "Al Park", "businessPhones": ["+1 555 0100"], "mobilePhone": "+1 555 0101" }] })));
    let v = contacts(&json!({ "max": 7 }), &mut get).unwrap();
    assert_eq!(v["contacts"][0]["phones"], json!(["+1 555 0100", "+1 555 0101"]));
    assert!(asked.borrow()[0].starts_with("/v1.0/me/contacts?$top=7&") && asked.borrow()[0].ends_with("&$orderby=displayName"));
}
