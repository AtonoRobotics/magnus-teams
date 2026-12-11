use super::exec::{address, call, pinned_client};
use super::schema::{any_object, connector_name, connector_of, org_connector_name, AuthKind, DefinedTool, Definition};
use super::{is_generated, token_revoked};
use crate::read_back::ReadBack;
use axum::extract::State as AxState;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

fn weather() -> Definition {
    Definition {
        title: "Weather".into(),
        description: "Forecasts".into(),
        base_url: "https://api.example.com/v2".into(),
        token: true,
        auth: None,
        tools: vec![DefinedTool {
            name: "forecast".into(),
            description: "A forecast".into(),
            method: "GET".into(),
            path: "/places/{city}/forecast".into(),
            input_schema: any_object(),
            risk: None,
            pagination: None,
        }],
        read_back: BTreeMap::new(),
    }
}

#[test]
fn a_token_that_could_not_be_revoked_says_why() {
    let e = token_revoked(Err((axum::http::StatusCode::INTERNAL_SERVER_ERROR, "the vault is locked".into()))).unwrap_err();
    assert!(format!("{e:#}").contains("the vault is locked"), "the cause was dropped: {e:#}");
    assert_eq!(token_revoked(Ok(2)).unwrap(), 2);
}

#[test]
fn a_definition_round_trips_through_its_address() {
    let d = weather();
    let Ok(url) = d.encoded() else { panic!("not encoded") };
    assert!(is_generated(&url));
    assert_eq!(Definition::decoded(&url), Some(d));
}

#[test]
fn it_must_be_https_with_no_key_in_the_address() {
    let mut d = weather();
    assert_eq!(d.check(false), Ok(()));
    d.base_url = "http://api.example.com".into();
    assert!(d.check(false).is_err());
    assert!(d.check(true).is_err(), "public cleartext http stays rejected even when private networks are allowed");
    d.base_url = "http://127.0.0.1:8080".into();
    assert!(d.check(false).is_err());
    assert!(d.check(true).is_ok(), "a test server may use http on loopback");
    d.base_url = "http://169.254.169.254".into();
    assert!(d.check(true).is_err(), "IMDS stays rejected even with allow_private=true");
    d.base_url = "https://user:secret@api.example.com".into();
    assert!(d.check(false).is_err());
    d.base_url = "https://api.example.com?key=abc".into();
    assert!(d.check(false).is_err());
}

#[test]
fn a_tool_path_stays_under_the_address() {
    let mut d = weather();
    d.tools[0].path = "/../admin".into();
    assert!(d.check(false).is_err());
    d = weather();
    let Ok((url, _)) = address(&d, &d.tools[0], &json!({ "city": "a/../../evil?x=1" })) else { panic!("no address") };
    assert_eq!(url.host_str(), Some("api.example.com"));
    assert!(url.path().starts_with("/v2/places/"), "an argument left the address: {url}");
    assert!(!url.as_str().contains("/evil?"), "an argument became a path: {url}");
}

#[test]
fn a_get_only_reads_and_writes_support_reversible_or_irreversible_plus_read_back() {
    let mut d = weather();
    d.tools.push(DefinedTool {
        name: "create_draft".into(),
        description: "draft".into(),
        method: "POST".into(),
        path: "/drafts".into(),
        input_schema: any_object(),
        risk: Some("reversible_write".into()),
        pagination: None,
    });
    d.tools.push(DefinedTool {
        name: "send_note".into(),
        description: "send".into(),
        method: "POST".into(),
        path: "/notes".into(),
        input_schema: any_object(),
        risk: None,
        pagination: None,
    });
    d.read_back.insert(
        "send_note".into(),
        ReadBack { read: "forecast".into(), input: BTreeMap::from([("city".into(), "/result/city".into())]), expect: BTreeMap::from([("/input/city".into(), "/city".into())]) },
    );
    assert_eq!(d.check(false), Ok(()));
    let Ok(c) = connector_of("alice", &d) else { panic!("no connector") };
    assert_eq!(c.tools["forecast"].risk, "read");
    assert_eq!(c.tools["create_draft"].risk, "reversible_write");
    assert_eq!(c.tools["send_note"].risk, "irreversible");
    assert!(c.read_back.contains_key("send_note"));
    assert_eq!(c.owner.as_deref(), Some("alice"));
    assert!(c.credential.is_some(), "a token connector keeps its token in the vault");

    // Writing with risk="read" is refused.
    d.tools[1].risk = Some("read".into());
    assert!(d.check(false).is_err());
}

#[tokio::test]
async fn custom_header_and_basic_auth_and_structured_json_work() {
    let seen: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
    let seen_get = seen.clone();
    let seen_post = seen.clone();
    let app = Router::new()
        .route(
            "/items/{id}",
            get(move |headers: HeaderMap| {
                let key = headers.get("x-api-key").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                seen_get.lock().unwrap().push((key, auth));
                async { Json(json!({ "id": "42", "status": "ready" })) }
            }),
        )
        .route(
            "/items",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                seen_post.lock().unwrap().push((String::new(), auth));
                async move { Json(json!({ "created": true, "title": body["title"] })) }
            }),
        )
        .with_state(());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move { axum::serve(listener, app).await });

    let mut d = Definition {
        title: "Inventory".into(),
        description: "Warehouse API".into(),
        base_url: format!("http://{addr}"),
        token: false,
        auth: Some(AuthKind::Header { header: "X-Api-Key".into() }),
        tools: vec![
            DefinedTool {
                name: "get_item".into(),
                description: "get".into(),
                method: "GET".into(),
                path: "/items/{id}".into(),
                input_schema: any_object(),
                risk: None,
                pagination: None,
            },
            DefinedTool {
                name: "create_item".into(),
                description: "create".into(),
                method: "POST".into(),
                path: "/items".into(),
                input_schema: any_object(),
                risk: Some("reversible_write".into()),
                pagination: None,
            },
        ],
        read_back: BTreeMap::new(),
    };
    assert_eq!(d.check(true), Ok(()));
    let out = call(&d, Some("k_secret_123"), &json!({ "name": "get_item", "arguments": { "id": "42" } }), true).await.unwrap();
    assert_eq!(out["structuredContent"]["status"], "ready");

    d.auth = Some(AuthKind::Basic);
    let out2 = call(&d, Some("acct_1:pw_secret"), &json!({ "name": "create_item", "arguments": { "title": "Widget" } }), true).await.unwrap();
    assert_eq!(out2["structuredContent"]["title"], "Widget");

    let calls = seen.lock().unwrap().clone();
    assert_eq!(calls[0].0, "k_secret_123");
    assert!(calls[1].1.starts_with("Basic "), "expected Basic auth header: {:?}", calls[1]);
    srv.abort();
    let _ = AxState::<()>;
}

#[tokio::test]
async fn a_private_address_is_refused_unless_the_server_allows_it() {
    let Ok(url) = url::Url::parse("https://127.0.0.1:9/") else { panic!("no url") };
    assert!(pinned_client(&url, false).await.is_err());
    assert!(pinned_client(&url, true).await.is_ok());
}

#[test]
fn two_people_can_use_the_same_title_and_org_names_deduplicate() {
    assert_ne!(connector_name("alice", "Weather"), connector_name("bob", "Weather"));
    assert_eq!(org_connector_name("Internal ERP", |n| n == "custom-internal-erp"), "custom-internal-erp-2");
}

#[tokio::test]
async fn address_enforces_segment_boundary_and_rejects_dot_segments_and_ctrl_secrets() {
    let mut d = weather();
    d.tools.push(DefinedTool {
        name: "twin".into(),
        description: "t".into(),
        method: "GET".into(),
        path: "/{a}/{b}".into(),
        input_schema: any_object(),
        risk: None,
        pagination: None,
    });
    assert!(address(&d, &d.tools[1], &json!({ "a": "..", "b": "v2-admin" })).is_err());

    // Direct path escaping to sibling prefix /v2-admin must fail segment boundary check under /v2.
    d.tools[1].path = "/../v2-admin".into();
    assert!(address(&d, &d.tools[1], &json!({})).is_err());

    // Exact base path (/v2) and subpath (/v2/items) are allowed.
    d.tools[1].path = "/".into();
    assert!(address(&d, &d.tools[1], &json!({})).is_ok());

    d.base_url = "http://127.0.0.1:9".into();
    d.tools[0].path = "/ok".into();
    let err = call(&d, Some("bad\r\nX-Inject: 1"), &json!({ "name": "forecast", "arguments": { "city": "nyc" } }), true).await.unwrap_err();
    assert!(matches!(err, crate::apps::CallError::NotSent(_)), "{err:?}");
}
