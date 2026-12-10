//! A workspace's own sign-in: kept under the workspace's key, which is never
//! a person's, and made only by its owner. sam owns the workspace, mo is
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

/// Only the owner signs the shared project in, and only to a granted app
/// people sign in to.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_owner_signs_a_granted_app_in() {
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

#[tokio::test(flavor = "multi_thread")]
async fn private_and_restricted_connectors_are_blocked_in_workspaces() {
    let restricted_apps = format!(
        "{APPS}[[connectors]]\nname = \"vault_app\"\nurl = \"https://vault.example/mcp\"\ncredential = \"connector_vault_app\"\nauth = \"oauth\"\naudience = \"internal\"\nlabel = \"private\"\naccess_groups = [\"finance\"]\n"
    );
    let s = server_with(&restricted_apps, |_| Router::new()).await;
    let (ws, sam, mo) = workspace(&s).await;

    // Personal generated connector owned by mo (even with a token stored).
    let mut own_mo = crate::catalog::connector(&crate::catalog::manifests()[0]);
    own_mo.name = "own_mo".into();
    own_mo.owner = Some("mo".into());
    own_mo.auth = None;
    own_mo.registration = None;
    own_mo.credential = Some("connector_own_mo".into());
    s.k.emit("person:mo", crate::events::Ev::ConnectorAdded { connector: own_mo.clone() }).await.unwrap();
    s.k.vault.put("connector_own_mo", "mo-secret").unwrap();

    // Workspace app list and capabilities exclude mo's private generated connector.
    let w = s.k.read(|st| st.shared.workspace(&ws).cloned().unwrap());
    let list = s.k.workspace_app_list(&w);
    assert!(!list.as_array().unwrap().iter().any(|a| a["name"] == "own_mo"), "private connector appeared in workspace_app_list: {list}");
    let (st, caps) = s.get(&sam, &format!("/v1/workspaces/{ws}/capabilities")).await;
    assert_eq!(st, 200, "{caps}");
    assert!(!caps.to_string().contains("own_mo"), "private connector leaked in capabilities: {caps}");

    // Granting a personal connector is 404; granting an access-restricted org connector is 403.
    let (st, v) = s.post(&sam, &format!("/v1/workspaces/{ws}/connectors"), json!({ "app": "own_mo", "roles": ["owner", "member"] })).await;
    assert_eq!(st, 404, "{v}");
    let (st, v) = s.post(&sam, &format!("/v1/workspaces/{ws}/connectors"), json!({ "app": "vault_app", "roles": ["owner", "member"] })).await;
    assert_eq!(st, 403, "{v}");

    // Even if restricted connector is granted in state, OAuth sign-in is 403 and room_app_workspace refuses members without access.
    s.k.emit(
        "person:sam",
        crate::events::Ev::Shared(crate::shared::Change::Connector {
            workspace: ws.clone(),
            app: "vault_app".into(),
            roles: vec![crate::shared::Role::Owner, crate::shared::Role::Member],
        }),
    )
    .await
    .unwrap();
    let (st, v) = s.post(&sam, &format!("/v1/workspaces/{ws}/connectors/vault_app/sign-in"), json!({ "redirect_uri": "http://127.0.0.1:1/cb" })).await;
    assert_eq!(st, 403, "{v}");

    signed_in(&s, "crm", &owner_key(&ws));
    signed_in(&s, "vault_app", &owner_key(&ws));
    let channel = s.k.read(|st| st.shared.workspace(&ws).unwrap().channels.keys().next().unwrap().clone());
    assert_eq!(s.post(&sam, &format!("/v1/workspaces/{ws}/channels/{channel}/agent"), json!({ "mode": "when_helpful" })).await.0, 200);
    let (st, msg) = s.post(&mo, &format!("/v1/workspaces/{ws}/channels/{channel}/messages"), json!({ "text": "Can someone summarize this?" })).await;
    assert_eq!(st, 200, "{msg}");
    let task = msg["task_id"].as_str().unwrap().to_string();
    let run = s.k.read(|st| st.runs.get(&st.tasks[&task].run_id).cloned().unwrap());
    assert_eq!(s.k.room_app_workspace(&run, &s.k.connector("crm").unwrap()), Some(ws));
    assert_eq!(s.k.room_app_workspace(&run, &s.k.connector("vault_app").unwrap()), None);
    assert_eq!(s.k.room_app_workspace(&run, &own_mo), None);
    s.done().await;
}
