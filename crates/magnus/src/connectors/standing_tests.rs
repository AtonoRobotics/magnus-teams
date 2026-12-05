//! A refresh on its way never undoes a Disconnect, a new sign-in or more
//! access asked for, and one sign-in's slow refresh holds up no other's.

use crate::admin_app::tests::{server_with, Server};
use crate::connectors::connection_name;
use crate::connectors::sign_in::Tokens;
use axum::Router;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

const APPS: &str =
    "[[connectors]]\nname = \"crm\"\nurl = \"https://crm.example/mcp\"\ncredential = \"connector_crm\"\nauth = \"oauth\"\naudience = \"internal\"\nlabel = \"private\"\n[web]\nallow_private_networks = true\n";

/// The app's authorization server: its token endpoint answers a refresh
/// only when let go, and its revocation endpoint counts what it revokes.
struct App {
    token: String,
    revoke: String,
    arrived: Arc<Notify>,
    go: Arc<Notify>,
    revoked: Arc<AtomicUsize>,
}

async fn app() -> App {
    let (arrived, go, revoked) = (Arc::new(Notify::new()), Arc::new(Notify::new()), Arc::new(AtomicUsize::new(0)));
    let (a, g, r) = (arrived.clone(), go.clone(), revoked.clone());
    let router = Router::new()
        .route(
            "/token",
            axum::routing::post(move || {
                let (a, g) = (a.clone(), g.clone());
                async move {
                    a.notify_one();
                    g.notified().await;
                    axum::Json(json!({ "access_token": "refreshed", "refresh_token": "rt2", "expires_in": 3600 }))
                }
            }),
        )
        .route(
            "/revoke",
            axum::routing::post(move || {
                let r = r.clone();
                async move {
                    r.fetch_add(1, Ordering::SeqCst);
                    axum::http::StatusCode::OK
                }
            }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, router).await });
    App { token: format!("{base}/token"), revoke: format!("{base}/revoke"), arrived, go, revoked }
}

fn tokens(app: &App, access: &str, expires_at: i64) -> Value {
    json!({ "access_token": access, "refresh_token": "rt", "expires_at": expires_at, "lifetime": 3600,
            "client": { "token_endpoint": app.token, "revocation_endpoint": app.revoke, "client_id": "magnus", "resource": "r" } })
}

fn sign_in(s: &Server, person: &str, t: Value) {
    s.k.vault.put(&connection_name("crm", person), &t.to_string()).unwrap();
}

fn stored(s: &Server, person: &str) -> Option<Value> {
    s.k.vault.get(&connection_name("crm", person)).unwrap().map(|r| serde_json::from_str(r.expose()).unwrap())
}

/// mo's expired sign-in, its refresh started and waiting at the app.
async fn refreshing(s: &Server, a: &App) -> tokio::task::JoinHandle<Option<String>> {
    sign_in(s, "mo", tokens(a, "old", 0));
    let (k, c) = (s.k.clone(), s.k.connector("crm").unwrap());
    let refresh = tokio::spawn(async move { k.connector_secret(&c, &crate::connectors::AccountRef::primary("mo")).await.unwrap().map(|t| t.expose().to_string()) });
    a.arrived.notified().await;
    refresh
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disconnect_during_a_refresh_stays_disconnected() {
    let s = server_with(APPS, |_| Router::new()).await;
    let a = app().await;
    let refresh = refreshing(&s, &a).await;
    assert!(s.k.disconnect("crm", &crate::connectors::AccountRef::primary("mo"), "person:mo").await.unwrap().is_some());
    a.go.notify_one();
    assert_eq!(refresh.await.unwrap(), None, "a refresh gave out a token after Disconnect");
    assert!(stored(&s, "mo").is_none(), "a refresh wrote the sign-in back after Disconnect");
    assert!(!s.k.connected(&s.k.connector("crm").unwrap(), "mo"));
    // The old tokens at Disconnect, then those the refresh was given after it.
    assert_eq!(a.revoked.load(Ordering::SeqCst), 4);
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_sign_in_during_a_refresh_is_kept() {
    let s = server_with(APPS, |_| Router::new()).await;
    let a = app().await;
    let refresh = refreshing(&s, &a).await;
    let later = chrono::Utc::now().timestamp() + 3600;
    let fresh: Tokens = serde_json::from_value(tokens(&a, "new, with more access", later)).unwrap();
    s.k.keep_sign_in("crm", &crate::connectors::AccountRef::primary("mo"), fresh).await.unwrap();
    a.go.notify_one();
    assert_eq!(refresh.await.unwrap().as_deref(), Some("new, with more access"));
    assert_eq!(stored(&s, "mo").unwrap()["access_token"], "new, with more access", "a refresh wrote the old sign-in over the new one");
    assert_eq!(a.revoked.load(Ordering::SeqCst), 0, "the new sign-in's grant was revoked");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn access_asked_for_during_a_refresh_is_kept() {
    let s = server_with(APPS, |_| Router::new()).await;
    let a = app().await;
    let refresh = refreshing(&s, &a).await;
    s.k.want_scopes("crm", &crate::connectors::AccountRef::primary("mo"), &["write".to_string()]).unwrap();
    a.go.notify_one();
    assert_eq!(refresh.await.unwrap().as_deref(), Some("refreshed"));
    let t = stored(&s, "mo").unwrap();
    assert_eq!((t["access_token"].as_str(), t["wants"].clone()), (Some("refreshed"), json!(["write"])), "{t}");
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_slow_refresh_holds_up_no_other_sign_in() {
    let s = server_with(APPS, |_| Router::new()).await;
    let a = app().await;
    let refresh = refreshing(&s, &a).await;
    sign_in(&s, "ana", tokens(&a, "ana's", chrono::Utc::now().timestamp() + 3600));
    let c = s.k.connector("crm").unwrap();
    let other = tokio::time::timeout(Duration::from_secs(5), s.k.connector_secret(&c, &crate::connectors::AccountRef::primary("ana"))).await;
    let other = other.expect("one person's slow refresh held up another's app call").unwrap();
    assert_eq!(other.map(|t| t.expose().to_string()).as_deref(), Some("ana's"));
    a.go.notify_one();
    assert_eq!(refresh.await.unwrap().as_deref(), Some("refreshed"));
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn disconnecting_one_suite_app_keeps_provider_grant_until_last_ends() {
    let cfg = format!(
        "{APPS}[[connectors]]\nname = \"cal\"\nurl = \"https://cal.example/mcp\"\ncredential = \"connector_cal\"\nauth = \"oauth\"\naudience = \"internal\"\nlabel = \"private\"\n"
    );
    let s = server_with(&cfg, |_| Router::new()).await;
    let a = app().await;
    let shared = tokens(&a, "suite-access", chrono::Utc::now().timestamp() + 3600);
    s.k.connecting.store.replace(&s.k.vault, &connection_name("crm", "mo"), &shared.to_string()).unwrap();
    s.k.connecting.store.replace(&s.k.vault, &connection_name("cal", "mo"), &shared.to_string()).unwrap();

    // Disconnecting `cal` removes `cal` locally without revoking `crm`'s shared grant at the provider.
    let (done, detail) = s.k.disconnect("cal", &crate::connectors::AccountRef::primary("mo"), "person:mo").await.unwrap().unwrap();
    assert!(!done && detail.starts_with(super::KEPT_FOR_SUITE), "{detail}");
    assert_eq!(a.revoked.load(Ordering::SeqCst), 0, "provider grant was revoked while sibling app still used it");
    assert!(s.k.connecting.store.get(&s.k.vault, &connection_name("cal", "mo")).unwrap().is_none());
    assert!(s.k.connecting.store.get(&s.k.vault, &connection_name("crm", "mo")).unwrap().is_some());

    // Disconnecting the last sibling (`crm`) revokes both refresh and access tokens at the provider.
    let (done, detail) = s.k.disconnect("crm", &crate::connectors::AccountRef::primary("mo"), "person:mo").await.unwrap().unwrap();
    assert!(done, "{detail}");
    assert_eq!(a.revoked.load(Ordering::SeqCst), 2, "provider grant was not revoked when the last app disconnected");
    s.done().await;
}

/// Removing an app ends every sign-in to it, but a grant a sibling app of
/// the same sign-in still uses is kept at the provider, as a Disconnect
/// keeps it: `cal` goes on working after `crm` is removed.
#[tokio::test(flavor = "multi_thread")]
async fn removing_an_app_keeps_a_grant_its_sibling_still_uses() {
    let cfg = format!(
        "{APPS}[[connectors]]\nname = \"cal\"\nurl = \"https://cal.example/mcp\"\ncredential = \"connector_cal\"\nauth = \"oauth\"\naudience = \"internal\"\nlabel = \"private\"\n"
    );
    let s = server_with(&cfg, |_| Router::new()).await;
    let a = app().await;
    let shared = tokens(&a, "suite-access", chrono::Utc::now().timestamp() + 3600);
    s.k.connecting.store.replace(&s.k.vault, &connection_name("crm", "mo"), &shared.to_string()).unwrap();
    s.k.connecting.store.replace(&s.k.vault, &connection_name("cal", "mo"), &shared.to_string()).unwrap();
    let crm = s.k.connector("crm").unwrap();
    assert_eq!(s.k.revoke_all(&crm).await.ok(), Some(1));
    assert_eq!(a.revoked.load(Ordering::SeqCst), 0, "the grant cal still uses was revoked at the provider");
    assert!(s.k.connecting.store.get(&s.k.vault, &connection_name("crm", "mo")).unwrap().is_none());
    assert!(s.k.connecting.store.get(&s.k.vault, &connection_name("cal", "mo")).unwrap().is_some());
    s.done().await;
}
