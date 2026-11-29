//! A workspace's own sign-in: kept under the workspace's key, which is never
//! a person's, and made only by a Team Admin. sam owns the workspace, mo is
//! a member.

use super::{is_workspace_owner, owner_key};
use crate::admin_app::tests::{server_with, Server};
use axum::Router;
use serde_json::json;

/// One app people sign in to, one with no sign-in, one the workspace is not granted.
const APPS: &str =
    "[[connectors]]\nname = \"crm\"\nurl = \"https://crm.example/mcp\"\ncredential = \"connector_crm\"\nauth = \"oauth\"\naudience = \"internal\"\nlabel = \"private\"\n\
                    [[connectors]]\nname = \"open\"\nurl = \"https://open.example/mcp\"\naudience = \"internal\"\nlabel = \"untrusted\"\n\
                    [[connectors]]\nname = \"forge\"\nurl = \"https://forge.example/mcp\"\ncredential = \"connector_forge\"\nauth = \"oauth\"\naudience = \"internal\"\nlabel = \"private\"\n";

fn signed_in(s: &Server, app: &str, owner: &str) {
    let t = json!({ "access_token": "at", "refresh_token": "rt", "client": { "token_endpoint": "http://127.0.0.1:9/token", "client_id": "magnus", "resource": "r" } });
    s.k.vault.put(&crate::connectors::connection_name(app, owner), &t.to_string()).unwrap();
}

/// The workspace, with crm and open granted to every role.
async fn workspace(s: &Server) -> (String, String, String) {
    let sam = s.token("sam").await;
    let (st, v) = s.post(&sam, "/v1/workspaces", json!({ "name": "Launch" })).await;
    assert_eq!(st, 200, "{v}");
    let ws = v["id"].as_str().unwrap().to_string();
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/members"), json!({ "person": "mo", "role": "member" })).await.0, 200);
    for app in ["crm", "open"] {
        assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/connectors"), json!({ "app": app, "roles": ["owner", "admin", "member"] })).await.0, 200);
    }
    (ws, sam, s.token("mo").await)
}

/// A workspace's key can never be a person's: a person id has no `:`.
#[test]
fn a_workspace_key_is_never_a_persons() {
    let key = owner_key("w1");
    assert!(is_workspace_owner(&key));
    assert!(!crate::accounts::valid_person_id(&key), "a workspace's key passes as a person id");
    for person in ["sam", "mo.b", "a_b-c"] {
        assert!(!is_workspace_owner(person), "{person}");
    }
}

/// The workspace's Apps section lists every app on the server: the roles
/// each is granted to, whether it signs in, and whether the workspace has.
#[tokio::test(flavor = "multi_thread")]
async fn the_workspaces_apps_say_whether_it_is_signed_in() {
    let s = server_with(APPS, |_| Router::new()).await;
    let (ws, _, _) = workspace(&s).await;
    signed_in(&s, "crm", &owner_key(&ws));
    let w = s.k.read(|st| st.shared.workspace(&ws).cloned().unwrap());
    let list = s.k.workspace_app_list(&w);
    let crm = list.as_array().unwrap().iter().find(|a| a["name"] == "crm").unwrap();
    assert_eq!((crm["signs_in"].as_bool(), crm["signed_in"].as_bool()), (Some(true), Some(true)), "{crm}");
    let forge = list.as_array().unwrap().iter().find(|a| a["name"] == "forge").unwrap();
    assert_eq!(forge["roles"], json!([]), "{forge}");
    s.done().await;
}

/// Only a Team Admin signs the workspace in, and only to a granted app
/// people sign in to.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_team_admin_signs_a_granted_app_in() {
    let s = server_with(APPS, |_| Router::new()).await;
    let (ws, sam, mo) = workspace(&s).await;
    let body = json!({ "redirect_uri": "http://127.0.0.1:1/cb" });
    assert_eq!(s.post(&mo, &format!("/v1/workspaces/{ws}/connectors/crm/sign-in"), body.clone()).await.0, 403);
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/connectors/forge/sign-in"), body.clone()).await.0, 404, "an app not granted was signed in");
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/connectors/open/sign-in"), body).await.0, 404, "an app with no sign-in was signed in");
    s.done().await;
}

/// The admin console lists people who connected an app; a workspace's own
/// sign-in is not a person.
#[test]
fn a_workspaces_sign_in_is_not_listed_as_a_person() {
    let vault = vec![crate::connectors::connection_name("crm", "mo"), crate::connectors::connection_name("crm", &owner_key("w1"))];
    assert_eq!(crate::admin_app::connectors::connected(&vault, &Default::default(), "crm"), vec!["mo".to_string()]);
}
