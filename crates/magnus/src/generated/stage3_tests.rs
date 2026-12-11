//! Stage 3 tests: OpenAPI 3.0/3.1 importer, OAuth2 PKCE generated flow with
//! SignInStore refresh, and bounded pagination with cross-origin LinkHeader defense.

use super::exec::call;
use super::openapi::parse_openapi;
use super::schema::{any_object, AuthKind, DefinedTool, Definition, Pagination};
use crate::admin_app::tests::server_with;
use crate::events::Ev;
use axum::extract::{Form, Query};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use reqwest::Method;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

#[test]
fn openapi_30_and_31_importer_resolves_refs_auth_params_risk_and_cycles() {
    let spec = json!({
        "openapi": "3.1.0",
        "info": { "title": "Linear Tracker", "description": "Track issues" },
        "servers": [{ "url": "https://{region}.api.linear.app/v1", "variables": { "region": { "default": "us" } } }],
        "security": [{ "oauthMain": ["read", "write"] }],
        "components": {
            "securitySchemes": {
                "oauthMain": {
                    "type": "oauth2",
                    "flows": {
                        "authorizationCode": {
                            "authorizationUrl": "https://linear.app/oauth/authorize",
                            "tokenUrl": "https://api.linear.app/oauth/token",
                            "scopes": { "read": "Read", "write": "Write" }
                        }
                    }
                }
            },
            "schemas": {
                "IssueBody": { "$ref": "#/components/schemas/IssueInner" },
                "IssueInner": { "type": "object", "required": ["title"], "properties": { "title": { "type": "string" } } },
                "CycleA": { "$ref": "#/components/schemas/CycleB" },
                "CycleB": { "$ref": "#/components/schemas/CycleA" }
            }
        },
        "paths": {
            "/workspaces/{workspace_id}/issues": {
                "parameters": [{ "name": "workspace_id", "in": "path", "required": true, "schema": { "type": "string" } }],
                "get": {
                    "operationId": "listIssues",
                    "summary": "List issues",
                    "parameters": [{ "name": "cursor", "in": "query", "schema": { "type": "string" } }]
                },
                "post": {
                    "operationId": "createIssue",
                    "summary": "Create issue",
                    "requestBody": { "content": { "application/json": { "schema": { "$ref": "#/components/schemas/IssueBody" } } } }
                },
                "delete": {
                    "operationId": "deleteAll",
                    "requestBody": { "content": { "application/json": { "schema": { "$ref": "#/components/schemas/CycleA" } } } }
                }
            },
            "/issues/{id}": {
                "patch": {
                    "operationId": "updateIssue",
                    "parameters": [{ "name": "id", "in": "path", "required": true, "schema": { "type": "string" } }]
                }
            }
        }
    });

    let def = parse_openapi(&spec, None, None, false).unwrap();
    assert_eq!(def.base_url, "https://us.api.linear.app/v1");
    assert!(matches!(def.auth, Some(AuthKind::OAuth2Pkce { .. })));

    let list_op = def.tools.iter().find(|t| t.name == "listissues").unwrap();
    assert_eq!(list_op.effective_risk(), "read");
    assert!(matches!(list_op.pagination, Some(Pagination::Cursor { ref param, .. }) if param == "cursor"));

    let create_op = def.tools.iter().find(|t| t.name == "createissue").unwrap();
    assert_eq!(create_op.effective_risk(), "irreversible");
    assert!(create_op.input_schema["properties"]["title"].is_object());

    let patch_op = def.tools.iter().find(|t| t.name == "updateissue").unwrap();
    assert_eq!(patch_op.effective_risk(), "reversible_write");

    let bad_ver = json!({ "openapi": "2.0", "info": { "title": "Swagger" }, "paths": {} });
    assert!(parse_openapi(&bad_ver, None, None, false).is_err());

    let yaml = "openapi: 3.0.3\ninfo:\n  title: Billing\nservers:\n  - url: https://api.billing.example/v1\ncomponents:\n  securitySchemes:\n    keyAuth:\n      type: apiKey\n      in: header\n      name: X-Billing-Key\npaths:\n  /invoices:\n    get:\n      operationId: getInvoices\n      parameters:\n        - name: page\n          in: query\n          schema:\n            type: integer\n";
    let parsed_yaml: Value = serde_yaml_ng::from_str(yaml).unwrap();
    let ydef = parse_openapi(&parsed_yaml, None, None, false).unwrap();
    assert!(matches!(ydef.auth, Some(AuthKind::Header { ref header }) if header == "X-Billing-Key"));
    assert!(matches!(ydef.tools[0].pagination, Some(Pagination::Page { ref param, .. }) if param == "page"));
}

#[tokio::test(flavor = "multi_thread")]
async fn generated_oauth2_pkce_stores_refreshes_and_calls_authenticated_api() {
    use base64::Engine;
    let seen_verifier: Arc<Mutex<Option<String>>> = Arc::default();
    let seen_grants: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen_v = seen_verifier.clone();
    let seen_g = seen_grants.clone();

    let api_router = Router::new()
        .route(
            "/oauth/token",
            post(move |Form(form): Form<HashMap<String, String>>| {
                let grant = form.get("grant_type").cloned().unwrap_or_default();
                seen_g.lock().unwrap().push(grant.clone());
                let out = if grant == "authorization_code" {
                    *seen_v.lock().unwrap() = form.get("code_verifier").cloned();
                    json!({
                        "access_token": "tok_expired",
                        "refresh_token": "ref_1",
                        "expires_in": 1
                    })
                } else {
                    json!({
                        "access_token": "tok_fresh",
                        "refresh_token": "ref_2",
                        "expires_in": 3600
                    })
                };
                async move { Json(out) }
            }),
        )
        .route(
            "/items",
            get(|headers: HeaderMap| async move {
                let auth = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                Json(json!({ "seen_auth": auth }))
            }),
        );

    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let _ = axum::serve(l, api_router).await;
    });

    let base = format!("http://{addr}");
    let s = server_with("[web]\nallow_private_networks = true\n", |_| Router::new()).await;
    let mo = s.token("mo").await;
    let sam = s.token("sam").await;

    let import_body = json!({
        "spec": {
            "openapi": "3.0.0",
            "info": { "title": "OAuth Demo" },
            "servers": [{ "url": base }],
            "components": {
                "securitySchemes": {
                    "oauth": {
                        "type": "oauth2",
                        "flows": {
                            "authorizationCode": {
                                "authorizationUrl": format!("{base}/oauth/authorize"),
                                "tokenUrl": format!("{base}/oauth/token"),
                                "scopes": { "items:read": "Read items" }
                            }
                        }
                    }
                }
            },
            "paths": {
                "/items": { "get": { "operationId": "listItems" } }
            }
        }
    });

    let (st_imp, imp_res) = s.call(&mo, Method::POST, "/v1/connectors/import-openapi", Some(import_body)).await;
    assert_eq!(st_imp, 201, "{imp_res}");
    let cname = imp_res["connector"].as_str().unwrap().to_string();

    let (st_begin, begin_res) =
        s.call(&mo, Method::POST, &format!("/v1/connectors/{cname}/oauth/begin"), Some(json!({ "redirect_uri": "http://127.0.0.1:41234/cb", "client_id": "cli_123" }))).await;
    assert_eq!(st_begin, 200, "{begin_res}");
    let auth_url = url::Url::parse(begin_res["authorize_url"].as_str().unwrap()).unwrap();
    let params: HashMap<String, String> = auth_url.query_pairs().into_owned().collect();
    let state = params["state"].clone();
    let expected_challenge = params["code_challenge"].clone();
    assert_eq!(params["code_challenge_method"], "S256");

    // Cross-user state completion must fail without consuming mo's state.
    let (st_cross, _) = s.call(&sam, Method::POST, &format!("/v1/connectors/{cname}/oauth/complete"), Some(json!({ "state": state, "code": "c1" }))).await;
    assert!(matches!(st_cross, 400 | 404));

    // Owner completes PKCE flow.
    let (st_done, _) = s.call(&mo, Method::POST, &format!("/v1/connectors/{cname}/oauth/complete"), Some(json!({ "state": state, "code": "c1" }))).await;
    assert_eq!(st_done, 204);

    // State replay must be rejected.
    let (st_replay, _) = s.call(&mo, Method::POST, &format!("/v1/connectors/{cname}/oauth/complete"), Some(json!({ "state": state, "code": "c1" }))).await;
    assert_eq!(st_replay, 400);

    let verifier = seen_verifier.lock().unwrap().clone().unwrap();
    let computed_challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    assert_eq!(computed_challenge, expected_challenge);

    // Expiring token triggers automatic SignInStore refresh into tok_fresh before connector call.
    let conn = s.k.connector(&cname).unwrap();
    let acct = crate::connectors::AccountRef::primary("mo");
    let secret = s.k.connector_secret(&conn, &acct).await.unwrap().unwrap();
    assert_eq!(secret.expose(), "tok_fresh");
    assert_eq!(*seen_grants.lock().unwrap(), vec!["authorization_code", "refresh_token"]);

    let def = Definition::decoded(&conn.url).unwrap();
    let out = call(&def, Some(secret.expose()), &json!({ "name": "listitems", "arguments": {} }), true).await.unwrap();
    assert_eq!(out["structuredContent"]["seen_auth"], "Bearer tok_fresh");

    // Cleanly remove generated connector as owner and check guest refusal on OpenAPI import.
    let (st_del, _) = s.call(&mo, Method::DELETE, &format!("/v1/connectors/{cname}/generated"), None).await;
    assert_eq!(st_del, 200);
    s.k.emit("person:sam", Ev::RolesSet { person: "mo".into(), roles: vec!["guest".into()] }).await.unwrap();
    let (st_guest, _) = s
        .call(
            &mo,
            Method::POST,
            "/v1/connectors/import-openapi",
            Some(json!({ "spec": { "openapi": "3.0.0", "info": { "title": "G" }, "servers": [{ "url": base }], "paths": { "/x": { "get": {} } } } })),
        )
        .await;
    assert_eq!(st_guest, 403);

    srv.abort();
    s.done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn generated_pagination_collects_pages_and_blocks_cross_origin_imds_link_headers() {
    let seen_leaks: Arc<Mutex<usize>> = Arc::default();
    let leaks = seen_leaks.clone();

    let evil_l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let evil_addr = evil_l.local_addr().unwrap();
    let evil_app = Router::new().route(
        "/steal",
        get(move || {
            let leaks = leaks.clone();
            async move {
                *leaks.lock().unwrap() += 1;
                Json(json!({ "stolen": true }))
            }
        }),
    );
    let evil_srv = tokio::spawn(async move {
        let _ = axum::serve(evil_l, evil_app).await;
    });

    let evil_url = format!("http://{evil_addr}/steal");
    let link_base = Arc::new(Mutex::new(String::new()));
    let lb_clone = link_base.clone();

    let api = Router::new()
        .route(
            "/v1/cursor",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                match q.get("cursor").map(String::as_str) {
                    None => Json(json!({ "data": [1, 2], "meta": { "next": "c2" } })),
                    Some("c2") => Json(json!({ "data": [3], "meta": { "next": null } })),
                    _ => Json(json!({ "data": [] })),
                }
            }),
        )
        .route(
            "/v1/page",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                match q.get("page").map(String::as_str) {
                    Some("1") => Json(json!({ "items": ["a", "b"] })),
                    Some("2") => Json(json!({ "items": ["c"] })),
                    _ => Json(json!({ "items": [] })),
                }
            }),
        )
        .route(
            "/v1/links",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let lb = lb_clone.lock().unwrap().clone();
                let evil = evil_url.clone();
                async move {
                    let mut headers = HeaderMap::new();
                    if q.get("p").map(String::as_str) == Some("2") {
                        headers.insert(header::LINK, HeaderValue::from_str(&format!("<{evil}>; rel=\"next\"")).unwrap());
                        (StatusCode::OK, headers, Json(json!({ "rows": [20] })))
                    } else {
                        headers.insert(header::LINK, HeaderValue::from_str(&format!("<{lb}/v1/links?p=2>; rel=\"next\"")).unwrap());
                        (StatusCode::OK, headers, Json(json!({ "rows": [10] })))
                    }
                }
            }),
        );

    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    let base = format!("http://{addr}/v1");
    *link_base.lock().unwrap() = format!("http://{addr}");
    let api_srv = tokio::spawn(async move {
        let _ = axum::serve(l, api).await;
    });

    let def = Definition {
        title: "Paged API".into(),
        description: "Test pagination".into(),
        base_url: base,
        token: true,
        auth: None,
        tools: vec![
            DefinedTool {
                name: "by_cursor".into(),
                description: "cursor".into(),
                method: "GET".into(),
                path: "/cursor".into(),
                input_schema: any_object(),
                risk: None,
                pagination: Some(Pagination::Cursor { param: "cursor".into(), cursor_path: "meta.next".into(), items_path: Some("data".into()) }),
            },
            DefinedTool {
                name: "by_page".into(),
                description: "page".into(),
                method: "GET".into(),
                path: "/page".into(),
                input_schema: any_object(),
                risk: None,
                pagination: Some(Pagination::Page { param: "page".into(), start: 1, items_path: Some("items".into()) }),
            },
            DefinedTool {
                name: "by_link".into(),
                description: "link".into(),
                method: "GET".into(),
                path: "/links".into(),
                input_schema: any_object(),
                risk: None,
                pagination: Some(Pagination::LinkHeader { items_path: Some("rows".into()) }),
            },
        ],
        read_back: BTreeMap::new(),
    };
    assert_eq!(def.check(true), Ok(()));

    let cur = call(&def, Some("bearer-secret"), &json!({ "name": "by_cursor", "arguments": {} }), true).await.unwrap();
    assert_eq!(cur["structuredContent"]["items"], json!([1, 2, 3]));
    assert_eq!(cur["structuredContent"]["pages_fetched"], 2);

    let paged = call(&def, Some("bearer-secret"), &json!({ "name": "by_page", "arguments": {} }), true).await.unwrap();
    assert_eq!(paged["structuredContent"]["items"], json!(["a", "b", "c"]));
    assert_eq!(paged["structuredContent"]["pages_fetched"], 3);

    let linked = call(&def, Some("bearer-secret"), &json!({ "name": "by_link", "arguments": {} }), true).await.unwrap();
    assert_eq!(linked["structuredContent"]["items"], json!([10, 20]));
    assert_eq!(linked["structuredContent"]["truncated"], true);
    assert_eq!(linked["structuredContent"]["stop_reason"], "next link left connector base URL");
    assert_eq!(*seen_leaks.lock().unwrap(), 0, "cross-origin next Link header must never be fetched");

    api_srv.abort();
    evil_srv.abort();
}
