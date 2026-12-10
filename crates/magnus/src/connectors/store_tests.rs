//! Signing in to a store, against a stand-in Shopify store: the address
//! the person is sent to, the callback checking the store's signature
//! before it hands the answer on, and the exchange of a signed answer's
//! code for a token kept with its store.

use super::*;
use crate::admin_app::tests::{server_with_lines, Server};
use crate::connectors::Standing;
use axum::extract::State;
use axum::http::header;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const PUBLIC: &str = "https://teams.example.com";
const CALLBACK: &str = "https://teams.example.com/v1/connections/callback";
pub(crate) const DESKTOP: &str = "http://127.0.0.1:9/callback";
pub(crate) const SECRET: &str = "shpss_the-apps-secret";

#[derive(Default)]
pub(crate) struct Fake {
    exchanged: Mutex<Vec<HashMap<String, String>>>,
    /// The tokens Magnus removed itself from the store with.
    removed: Mutex<Vec<String>>,
    /// Whether the store refuses the token it is removed with.
    refuses: std::sync::atomic::AtomicBool,
}

async fn remove(State(f): State<Arc<Fake>>, headers: axum::http::HeaderMap) -> axum::http::StatusCode {
    if f.refuses.load(std::sync::atomic::Ordering::SeqCst) {
        return axum::http::StatusCode::UNAUTHORIZED;
    }
    f.removed.lock().unwrap().push(headers.get("x-shopify-access-token").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string());
    axum::http::StatusCode::OK
}

async fn token(State(f): State<Arc<Fake>>, axum::Form(form): axum::Form<HashMap<String, String>>) -> Json<Value> {
    f.exchanged.lock().unwrap().push(form);
    Json(
        json!({ "access_token": "shpat_store-access", "scope": "read_products,read_orders,read_reports,read_inventory", "expires_in": 3600, "refresh_token": "shprt_refresh", "refresh_token_expires_in": 7_776_000 }),
    )
}

/// A stand-in for the store `host`, which exchanges codes and removes the app.
pub(crate) async fn store(host: &str) -> Arc<Fake> {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let f = Arc::new(Fake::default());
    stand_in::set(host, &format!("http://{}", l.local_addr().unwrap())).unwrap();
    let app = Router::new().route("/admin/oauth/access_token", post(token)).route("/admin/api_permissions/current.json", axum::routing::delete(remove)).with_state(f.clone());
    tokio::spawn(async move { axum::serve(l, app).await });
    f
}

/// A server with a public address, whose Shopify app client is provisioned.
pub(crate) async fn server() -> Server {
    let s = server_with_lines(&format!("public_url = \"{PUBLIC}\""), "[web]\nallow_private_networks = true\n", |_| Router::new()).await;
    crate::registrations::provision(&s.k.vault, "shopify", Some("the-app-id"), Some(SECRET)).unwrap();
    s
}

fn query(u: &str) -> HashMap<String, String> {
    url::Url::parse(u).unwrap().query_pairs().into_owned().collect()
}

/// The store's answer, signed as Shopify signs it: every field but
/// `hmac`, sorted and joined, HMAC-SHA256 with the app's secret, in hex.
pub(crate) fn signed_answer(fields: &[(&str, &str)], secret: &str) -> String {
    let mut parts: Vec<String> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
    parts.sort();
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(parts.join("&").as_bytes());
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in fields {
        q.append_pair(k, v);
    }
    q.append_pair("hmac", &hex::encode(mac.finalize().into_bytes()));
    q.finish()
}

pub(crate) async fn came_back_to(s: &Server, query: &str) -> (u16, Option<String>) {
    let no_redirects = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let r = no_redirects.get(format!("{}{}?{query}", s.base, client_metadata::CALLBACK_PATH)).send().await.unwrap();
    (r.status().as_u16(), r.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()))
}

/// `person` connected to the store `host` (a stand-in), through its
/// signed sign-in.
pub(crate) async fn connected(s: &Server, person: &str, host: &str) {
    let c = s.k.connector("shopify").unwrap();
    let (_, state) = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary(person), DESKTOP, Some(host)).await.unwrap();
    let now = chrono::Utc::now().timestamp().to_string();
    let answer = signed_answer(&[("code", "the-code"), ("shop", host), ("state", &state), ("timestamp", &now)], SECRET);
    came_back_to(s, &answer).await;
    s.k.connector_sign_in_complete("shopify", person, &state, "the-code", None).await.unwrap();
    assert_eq!(s.k.connection_store("shopify", &crate::connectors::AccountRef::primary(person)).as_deref(), Some(host));
}

/// A store stands in for one test alone: a second test naming the same
/// store would send its sign-in to the first test's store, at random, as
/// the tests run at once.
#[test]
fn a_store_stands_in_for_one_test_alone() {
    stand_in::set("only-here.myshopify.com", "http://127.0.0.1:1").unwrap();
    let e = stand_in::set("only-here.myshopify.com", "http://127.0.0.1:2").unwrap_err();
    assert!(e.contains("already stands in for another test"), "{e}");
    assert_eq!(stand_in::get("only-here.myshopify.com").as_deref(), Some("http://127.0.0.1:1"));
}

/// Shopify's signature is checked over the fields as they came and as
/// decoded; a wrong secret, a changed field or no signature is not one.
#[test]
fn only_an_answer_signed_with_the_apps_secret_is_signed() {
    let now = chrono::Utc::now().timestamp().to_string();
    let fields = [("code", "abc"), ("host", "YWRtaW4uc2hvcGlmeS5jb20vc3RvcmUvYWNtZQ=="), ("shop", "acme.myshopify.com"), ("state", "s1"), ("timestamp", &now)];
    let q = signed_answer(&fields, SECRET);
    assert!(signed(&q, SECRET), "{q}");
    assert!(!signed(&q, "another-secret"));
    assert!(!signed(&q.replace("code=abc", "code=abd"), SECRET), "a changed code");
    assert!(!signed(&q.replace("hmac=", "x="), SECRET), "no signature");
    assert!(!signed("code=abc&shop=acme.myshopify.com&hmac=zz", SECRET), "a signature that is not hex");
    assert_eq!(answer_problem(&q, "acme.myshopify.com", Some(SECRET)), None);
    assert!(answer_problem(&q, "other.myshopify.com", Some(SECRET)).is_some(), "the answer of another store");
    assert!(answer_problem(&q, "acme.myshopify.com", None).is_some(), "nothing to check it with");
}

/// The person names their store; the browser goes to that store's own
/// sign-in with the app's client ID, the manifest's read scopes and this
/// server's callback. Only the store's signed answer is handed on with
/// its code; the person's session finishes it, the code is exchanged at
/// the store with the app's secret, and the store is kept with the token.
#[tokio::test(flavor = "multi_thread")]
async fn a_store_is_connected_through_its_own_signed_sign_in() {
    let f = store("acme.myshopify.com").await;
    let s = server().await;
    let c = s.k.connector("shopify").unwrap();
    assert!(s.k.provider_ready(&c), "provisioned, on a server with a public address");
    let (address, state) = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, Some("Acme")).await.unwrap();
    let origin = stand_in::get("acme.myshopify.com").unwrap();
    assert!(address.starts_with(&format!("{origin}/admin/oauth/authorize?")), "{address}");
    let q = query(&address);
    assert_eq!(
        (q["client_id"].as_str(), q["scope"].as_str(), q["redirect_uri"].as_str(), q["state"].as_str()),
        ("the-app-id", "read_products,read_orders,read_reports,read_inventory,write_draft_orders,write_orders", CALLBACK, state.as_str())
    );
    assert!(!address.contains(SECRET) && !q.contains_key("grant_options[]"), "an offline sign-in, with no secret in the address: {address}");

    // An answer that is not the store's is not handed on with its code.
    let forged = signed_answer(&[("code", "stolen"), ("shop", "acme.myshopify.com"), ("state", &state)], "not-the-secret");
    let (status, to) = came_back_to(&s, &forged).await;
    let back = query(&to.unwrap());
    assert_eq!((status, back.get("code"), back["error"].as_str()), (302, None, "access_denied"));
    let other = signed_answer(&[("code", "theirs"), ("shop", "other.myshopify.com"), ("state", &state)], SECRET);
    assert!(!query(&came_back_to(&s, &other).await.1.unwrap()).contains_key("code"), "another store's answer");
    // Unsigned, it is not finished even with the code.
    assert!(s.k.connector_sign_in_complete("shopify", "mo", &state, "stolen", None).await.is_err());

    // The store's own answer is handed on to the desktop, and finished there.
    let (_, state) = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, Some("acme.myshopify.com")).await.unwrap();
    let now = chrono::Utc::now().timestamp().to_string();
    let answer = signed_answer(&[("code", "the-code"), ("shop", "acme.myshopify.com"), ("state", &state), ("timestamp", &now)], SECRET);
    let (status, to) = came_back_to(&s, &answer).await;
    let to = to.unwrap();
    assert!(status == 302 && to.starts_with(&format!("{DESKTOP}?")), "{status} {to}");
    assert_eq!(query(&to)["code"], "the-code");
    assert!(s.k.connector_sign_in_complete("shopify", "sam", &state, "the-code", None).await.is_err(), "someone else finished mo's sign-in");
    s.k.connector_sign_in_complete("shopify", "mo", &state, "the-code", None).await.unwrap();
    let form = f.exchanged.lock().unwrap().last().cloned().unwrap();
    assert_eq!((form["client_id"].as_str(), form["client_secret"].as_str(), form["code"].as_str(), form["expiring"].as_str()), ("the-app-id", SECRET, "the-code", "1"));
    let (standing, _, account) = s.k.standing(&c, "mo").await;
    assert_eq!((standing, account.as_deref()), (Standing::Connected, Some("acme.myshopify.com")));
    assert_eq!(s.k.connection_store("shopify", &crate::connectors::AccountRef::primary("mo")).as_deref(), Some("acme.myshopify.com"));
    assert_eq!(s.k.connector_secret(&c, &crate::connectors::AccountRef::primary("mo")).await.unwrap().map(|t| t.expose().to_string()).as_deref(), Some("shpat_store-access"));
    // Its calls reach that store, and only it.
    assert_eq!(crate::brokered::hosts_for(&c, s.k.connection_store("shopify", &crate::connectors::AccountRef::primary("mo")).as_deref()).unwrap(), ["acme.myshopify.com"]);

    // Signing in again names no store: it is the one connected before.
    let (again, _) = s.k.connector_sign_in(&c, "mo", DESKTOP).await.unwrap();
    assert!(again.starts_with(&format!("{origin}/admin/oauth/authorize?")), "{again}");
    s.done().await;
}

/// A name that is not a store's is refused before anyone is sent
/// anywhere; with no name and no store connected before, the person is
/// asked for it; and a sign-in coming back anywhere else is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_store_is_named_as_one_and_comes_back_here() {
    let s = server().await;
    let c = s.k.connector("shopify").unwrap();
    for bad in ["evil.com", "acme.myshopify.com.evil.com", "a.b.myshopify.com", "acme.myshopify.com:8443", "acme/admin"] {
        let e = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, Some(bad)).await.unwrap_err().to_string();
        assert!(e.contains("is not a Shopify store's name"), "{bad}: {e}");
    }
    let e = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, None).await.unwrap_err().to_string();
    assert!(e.contains("name your Shopify store"), "{e}");
    assert!(s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), "https://elsewhere.example/connected", Some("acme")).await.is_err());
    // From a browser, it comes back to this server's own page.
    assert!(s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), &format!("{PUBLIC}/connected"), Some("acme")).await.is_ok());
    s.done().await;
}

/// Without the app's secret here, a store cannot be connected, and its
/// card says so.
#[tokio::test(flavor = "multi_thread")]
async fn without_the_apps_secret_a_store_cannot_be_connected() {
    let s = server_with_lines(&format!("public_url = \"{PUBLIC}\""), "", |_| Router::new()).await;
    let c = s.k.connector("shopify").unwrap();
    assert!(!s.k.provider_ready(&c));
    let e = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, Some("acme")).await.unwrap_err().to_string();
    assert!(e.contains("cannot be connected on this server yet"), "{e}");
    s.done().await;
}

/// `person` presses Disconnect: its status and answer.
async fn gone(s: &Server, person: &str) -> (u16, Value) {
    let t = s.token(person).await;
    s.call(&t, reqwest::Method::DELETE, "/v1/connectors/shopify/connection", None).await
}

/// Disconnect removes Magnus from the store, which ends every sign-in to
/// it: so while someone else here is still connected to the store, it stays,
/// the person is not sent to remove it there, and the last one's
/// Disconnect removes it, with that person's token. A store that refuses
/// the token is not taken as having removed it.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_disconnect_from_a_store_removes_magnus_from_it() {
    let f = store("leaving.myshopify.com").await;
    let s = server().await;
    let c = s.k.connector("shopify").unwrap();
    connected(&s, "mo", "leaving.myshopify.com").await;
    connected(&s, "sam", "leaving.myshopify.com").await;

    let (status, v) = gone(&s, "mo").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!((v["at_provider"].as_bool(), v["kept_for_others"].as_bool(), v["remove_at"].is_null()), (Some(false), Some(true), true), "{v}");
    assert!(f.removed.lock().unwrap().is_empty(), "removed while sam is still connected");
    assert_ne!(s.k.standing(&c, "mo").await.0, Standing::Connected);
    assert_eq!(s.k.standing(&c, "sam").await.0, Standing::Connected, "sam's sign-in stands");

    let (status, v) = gone(&s, "sam").await;
    assert_eq!(status, 200, "{v}");
    assert_eq!((v["at_provider"].as_bool(), v["kept_for_others"].as_bool()), (Some(true), Some(false)), "{v}");
    assert_eq!(*f.removed.lock().unwrap(), ["shpat_store-access"]);
    assert_ne!(s.k.standing(&c, "sam").await.0, Standing::Connected);

    // A refused token: ended here, and the person is told where to remove it.
    connected(&s, "mo", "leaving.myshopify.com").await;
    f.refuses.store(true, std::sync::atomic::Ordering::SeqCst);
    let (_, v) = gone(&s, "mo").await;
    assert_eq!(v["at_provider"].as_bool(), Some(false), "{v}");
    assert!(v["detail"].as_str().unwrap().contains("remove it there"), "{v}");
    assert_eq!(v["remove_at"].as_str(), Some("https://admin.shopify.com/settings/apps"), "{v}");
    assert_eq!(f.removed.lock().unwrap().len(), 1);
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stale_store_callback_timestamp_is_rejected() {
    let _f = store("stale.myshopify.com").await;
    let s = server().await;
    let c = s.k.connector("shopify").unwrap();
    let (_, state) = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, Some("stale.myshopify.com")).await.unwrap();
    let old = (chrono::Utc::now().timestamp() - 3600).to_string();
    let answer = signed_answer(&[("code", "the-code"), ("shop", "stale.myshopify.com"), ("state", &state), ("timestamp", &old)], SECRET);
    let (status, to) = came_back_to(&s, &answer).await;
    assert_eq!(status, 302);
    let q = query(&to.unwrap());
    assert_eq!(q.get("error").map(String::as_str), Some("access_denied"));
    assert!(!q.contains_key("code"), "stale Shopify callback kept authorization code");
    assert!(s.k.connector_sign_in_complete("shopify", "mo", &state, "the-code", None).await.is_err());
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn substituted_code_cannot_finish_a_signed_store_callback() {
    let _f = store("swap.myshopify.com").await;
    let s = server().await;
    let c = s.k.connector("shopify").unwrap();
    let (_, state) = s.k.store_sign_in(&c, &crate::connectors::AccountRef::primary("mo"), DESKTOP, Some("swap.myshopify.com")).await.unwrap();
    let now = chrono::Utc::now().timestamp().to_string();
    let answer = signed_answer(&[("code", "real-code"), ("shop", "swap.myshopify.com"), ("state", &state), ("timestamp", &now)], SECRET);
    let (status, _) = came_back_to(&s, &answer).await;
    assert_eq!(status, 302);
    assert!(s.k.connector_sign_in_complete("shopify", "mo", &state, "other-code", None).await.is_err());
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lapsed_store_token_still_uninstalls_on_disconnect() {
    let f = store("lapsed.myshopify.com").await;
    let s = server().await;
    connected(&s, "mo", "lapsed.myshopify.com").await;
    let mut tok: Value = serde_json::from_str(s.k.vault.get("connector_shopify__mo").unwrap().unwrap().expose()).unwrap();
    tok["lapsed"] = json!(true);
    s.k.connecting.store.replace(&s.k.vault, "connector_shopify__mo", &tok.to_string()).unwrap();
    let (status, v) = gone(&s, "mo").await;
    assert_eq!((status, v["at_provider"].as_bool()), (200, Some(true)), "{v}");
    assert_eq!(*f.removed.lock().unwrap(), ["shpat_store-access"]);
    s.done().await;
}
