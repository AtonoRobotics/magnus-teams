//! Signing in with the server's client ID metadata document, against a
//! stand-in authorization server that takes one: the document itself, the
//! sign-in address, the callback handing the answer on, and the token
//! exchange.

use super::*;
use crate::admin_app::tests::{server_with_lines, Server};
use crate::connectors::{connection_name, Standing};
use axum::routing::{get, post};
use std::collections::HashMap;
use std::sync::Mutex;

const PUBLIC: &str = "https://teams.example.com";
const DOCUMENT: &str = "https://teams.example.com/v1/connections/client-metadata.json";
const CALLBACK: &str = "https://teams.example.com/v1/connections/callback";
const DESKTOP: &str = "http://127.0.0.1:9/callback";

#[derive(Default)]
struct Fake {
    base: String,
    /// Whether its metadata says it takes a client ID metadata document.
    refuses_documents: bool,
    /// Each token request's form.
    exchanged: Mutex<Vec<HashMap<String, String>>>,
}

type F = State<Arc<Fake>>;

async fn mcp(State(f): F) -> Response {
    (StatusCode::UNAUTHORIZED, [(header::WWW_AUTHENTICATE, format!("Bearer resource_metadata=\"{}/prm\"", f.base))]).into_response()
}

async fn prm(State(f): F) -> Json<Value> {
    Json(json!({ "resource": format!("{}/mcp", f.base), "authorization_servers": [f.base] }))
}

/// No registration endpoint, as Shopify's has none.
async fn asm(State(f): F) -> Json<Value> {
    let b = &f.base;
    Json(json!({
        "issuer": b, "authorization_endpoint": format!("{b}/authorize"), "token_endpoint": format!("{b}/token"),
        "code_challenge_methods_supported": ["S256"], "token_endpoint_auth_methods_supported": ["none"],
        "client_id_metadata_document_supported": !f.refuses_documents,
    }))
}

async fn token(State(f): F, axum::Form(form): axum::Form<HashMap<String, String>>) -> Json<Value> {
    f.exchanged.lock().unwrap().push(form);
    Json(json!({ "access_token": "shop-access", "refresh_token": "shop-refresh", "expires_in": 3600, "token_type": "Bearer" }))
}

async fn fake(refuses_documents: bool) -> Arc<Fake> {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let f = Arc::new(Fake { base: format!("http://{}", l.local_addr().unwrap()), refuses_documents, ..Default::default() });
    let app = Router::new()
        .route("/mcp", post(mcp))
        .route("/prm", get(prm))
        .route("/.well-known/oauth-authorization-server", get(asm))
        .route("/token", post(token))
        .with_state(f.clone());
    tokio::spawn(async move { axum::serve(l, app).await });
    f
}

/// A server with the app `shop`, which signs in with the document; with a
/// public address when `public`.
async fn server(f: &Fake, public: bool) -> Server {
    let at = if public { format!("public_url = \"{PUBLIC}\"") } else { String::new() };
    let more = format!(
        "[[connectors]]\nname = \"shop\"\nurl = \"{}/mcp\"\ncredential = \"connector_shop\"\nauth = \"oauth\"\naudience = \"private\"\nlabel = \"private+untrusted\"\ncimd = true\n[web]\nallow_private_networks = true\n",
        f.base
    );
    server_with_lines(&at, &more, |_| Router::new()).await
}

fn query(u: &str) -> HashMap<String, String> {
    url::Url::parse(u).unwrap().query_pairs().into_owned().collect()
}

/// Where the callback sends the browser that came back with `query`, if anywhere.
async fn came_back_to(s: &Server, query: &str) -> (u16, Option<String>) {
    let no_redirects = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let r = no_redirects.get(format!("{}{CALLBACK_PATH}?{query}", s.base)).send().await.unwrap();
    (r.status().as_u16(), r.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_string()))
}

/// The document names Magnus, its one redirect and no secret, and its
/// client ID is exactly its own address: https, with a path, and no query
/// or fragment (the draft's rules for a client ID).
#[test]
fn the_documents_client_id_is_its_own_address() {
    let public = PublicUrl::parse("https://teams.example.com/").unwrap();
    let d = document(&public);
    assert_eq!(d["client_id"], DOCUMENT);
    assert_eq!(client_id(&public), public.join(DOCUMENT_PATH));
    assert_eq!(d["client_name"], "Magnus");
    assert_eq!(d["client_uri"], PUBLIC);
    assert_eq!(d["redirect_uris"], json!([CALLBACK]));
    assert_eq!(d["grant_types"], json!(["authorization_code", "refresh_token"]));
    assert_eq!(d["response_types"], json!(["code"]));
    assert_eq!(d["token_endpoint_auth_method"], "none");
    assert!(d.get("client_secret").is_none() && d.get("client_secret_expires_at").is_none());
    let u = url::Url::parse(d["client_id"].as_str().unwrap()).unwrap();
    assert!(u.scheme() == "https" && u.path() == DOCUMENT_PATH && u.query().is_none() && u.fragment().is_none(), "{u}");
}

/// Anyone, with no session, is served the document, and it is the one the
/// config makes; a server with no public address serves none.
#[tokio::test(flavor = "multi_thread")]
async fn the_document_is_served_to_anyone() {
    let f = fake(false).await;
    let s = server(&f, true).await;
    let r = reqwest::get(format!("{}{DOCUMENT_PATH}", s.base)).await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("application/json"));
    assert_eq!(r.headers()[header::CACHE_CONTROL], format!("public, max-age={DOCUMENT_CACHE_SECS}").as_str());
    let served: Value = r.json().await.unwrap();
    assert_eq!(served, document(&PublicUrl::parse(PUBLIC).unwrap()));
    assert_eq!(served["client_id"], DOCUMENT);
    let none = server(&f, false).await;
    assert_eq!(reqwest::get(format!("{}{DOCUMENT_PATH}", none.base)).await.unwrap().status(), 404);
    s.done().await;
    none.done().await;
}

/// The sign-in sends the document's address as the client ID, a PKCE
/// challenge and no secret; the provider's answer, sent to this server's
/// callback, is handed on to the desktop's address; and the exchange sends
/// the same client ID, the verifier and the callback, and no secret.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_with_the_document_connects_through_the_callback() {
    let f = fake(false).await;
    let s = server(&f, true).await;
    let c = s.k.connector("shop").unwrap();
    let (address, state) = s.k.connector_sign_in(&c, "mo", DESKTOP).await.unwrap();
    let q = query(&address);
    assert_eq!(q["client_id"], DOCUMENT);
    assert_eq!(q["redirect_uri"], CALLBACK, "the provider sends the browser to this server, the document's one redirect");
    assert_eq!(q["code_challenge_method"], "S256");
    assert!(q.contains_key("code_challenge") && !address.contains("secret"), "{address}");

    // The callback hands the answer on, and the sign-in still waits.
    let (status, to) = came_back_to(&s, &format!("state={state}&code=the-code&iss=https%3A%2F%2Fexample.org")).await;
    assert_eq!(status, 302);
    let to = to.unwrap();
    assert!(to.starts_with(&format!("{DESKTOP}?")), "{to}");
    let back = query(&to);
    assert_eq!((back["code"].as_str(), back["state"].as_str(), back["iss"].as_str()), ("the-code", state.as_str(), "https://example.org"));
    // Nothing waits for another state.
    assert_eq!(came_back_to(&s, "state=unknown&code=x").await, (404, None));
    assert_eq!(came_back_to(&s, "code=x").await, (404, None));

    // The person's own session finishes it, at the desktop.
    assert!(s.k.connector_sign_in_complete("shop", "sam", &state, "the-code", None).await.is_err(), "someone else finished mo's sign-in");
    s.k.connector_sign_in_complete("shop", "mo", &state, "the-code", None).await.unwrap();
    let form = f.exchanged.lock().unwrap().last().cloned().unwrap();
    assert_eq!(form["client_id"], DOCUMENT);
    assert_eq!(form["redirect_uri"], CALLBACK, "the exchange repeats the redirect the provider was sent");
    assert_eq!(crate::oauth::challenge(&form["code_verifier"]), q["code_challenge"]);
    assert!(!form.contains_key("client_secret"));
    assert_eq!(s.k.standing(&c, "mo").await.0, Standing::Connected);
    let kept: Value = serde_json::from_str(s.k.vault.get(&connection_name("shop", "mo")).unwrap().unwrap().expose()).unwrap();
    assert_eq!((kept["client"]["client_id"].as_str(), kept["client"]["client_secret"].as_str()), (Some(DOCUMENT), None));
    // Once finished, the callback has nothing to hand on.
    assert_eq!(came_back_to(&s, &format!("state={state}&code=again")).await, (404, None));
    s.done().await;
}

/// From a browser, the answer is handed on to this server's own page,
/// which finishes it in the person's session.
#[tokio::test(flavor = "multi_thread")]
async fn from_a_browser_the_answer_goes_to_the_servers_own_page() {
    let f = fake(false).await;
    let s = server(&f, true).await;
    let c = s.k.connector("shop").unwrap();
    assert_eq!(s.k.web_return(&c).as_deref(), Some("https://teams.example.com/connected"));
    let (address, state) = s.k.connector_sign_in(&c, "mo", "https://teams.example.com/connected").await.unwrap();
    assert_eq!(query(&address)["redirect_uri"], CALLBACK);
    let (status, to) = came_back_to(&s, &format!("state={state}&error=access_denied&error_description=No")).await;
    assert_eq!(status, 302);
    let to = to.unwrap();
    assert!(to.starts_with("https://teams.example.com/connected?"), "{to}");
    assert_eq!((query(&to)["error"].as_str(), query(&to)["error_description"].as_str()), ("access_denied", "No"));
    // Any other address is refused when the sign-in starts.
    assert!(s.k.connector_sign_in(&c, "mo", "https://elsewhere.example/connected").await.is_err());
    s.done().await;
}

/// With no public address there is no client ID: the connector is not
/// ready, its card says so as an unprovisioned client's does, and a
/// sign-in is refused saying why.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_public_address_it_is_not_ready() {
    let f = fake(false).await;
    let s = server(&f, false).await;
    let c = s.k.connector("shop").unwrap();
    assert!(!s.k.provider_ready(&c));
    let mo = s.token("mo").await;
    let (status, card) = s.get(&mo, "/v1/connectors/shop").await;
    assert_eq!((status, card["ready"].clone()), (200, json!(false)));
    let e = s.k.connector_sign_in(&c, "mo", DESKTOP).await.unwrap_err().to_string();
    assert!(e.contains("no public address"), "{e}");
    let ready = server(&f, true).await;
    assert!(ready.k.provider_ready(&ready.k.connector("shop").unwrap()));
    s.done().await;
    ready.done().await;
}

/// A provider that does not say it takes a document is not sent one.
#[tokio::test(flavor = "multi_thread")]
async fn a_provider_that_takes_no_document_is_refused() {
    let f = fake(true).await;
    let s = server(&f, true).await;
    let c = s.k.connector("shop").unwrap();
    let e = s.k.connector_sign_in(&c, "mo", DESKTOP).await.unwrap_err().to_string();
    assert!(e.contains("does not take a client ID metadata document"), "{e}");
    s.done().await;
}
