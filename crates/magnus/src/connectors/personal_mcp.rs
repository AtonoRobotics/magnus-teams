//! 1-click personal remote MCP server registration (`POST /v1/me/connectors/mcp`)
//! and removal (`DELETE /v1/me/connectors/{name}`).
//!
//! Every personal remote MCP connector is strictly owned by the caller
//! (`owner: Some(person.id)`), locked to `audience: "public"` and
//! `label: "private+untrusted"`, validates its endpoint against SSRF (`url_guard`),
//! refuses inline tokens/client secrets, and classifies tools fail-safely from
//! both tool name tokens and MCP annotations.

use super::discovery::{asks_sign_in, discover, own_name};
use super::routes::name_from;
use super::{credential_name, safe_risk_from_annotations, OAUTH};
use crate::api::err;
use crate::api_error::ApiResult;
use crate::config::{Connector, ToolClass};
use crate::consent::terms;
use crate::events::Ev;
use crate::extract::{Body, Caller};
use crate::kernel::Kernel;
use crate::people::rights;
use crate::tool_gate::Change;
use axum::extract::{Path, State as AxState};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

type K = AxState<Arc<Kernel>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddPersonalMcp {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    client_id: Option<Value>,
}

pub(super) fn router() -> Router<Arc<Kernel>> {
    Router::new().route("/v1/me/connectors/mcp", post(add_personal_mcp)).route("/v1/me/connectors/{name}", delete(remove_personal_mcp))
}

fn personal_mcp_name(person: &str, url: &str, own_title: Option<&str>, taken: impl Fn(&str) -> bool) -> String {
    let base_slug = name_from(url, own_title, |_| false);
    let hash8 = &hex::encode(Sha256::digest(person.as_bytes()))[..8];
    let stem = format!("mcp-{base_slug}-{hash8}");
    let mut name = stem.clone();
    let mut n = 2usize;
    while taken(&name) {
        name = format!("{stem}-{n}");
        n += 1;
    }
    name
}

async fn add_personal_mcp(AxState(k): K, Caller(p): Caller, Body(b): Body<AddPersonalMcp>) -> ApiResult {
    if rights(&p).held_to_guest_limits() {
        return Ok(err(StatusCode::FORBIDDEN, "guests may only read and chat, not connect new MCP servers"));
    }
    if b.token.as_deref().is_some_and(|t| !t.trim().is_empty()) || b.client_id.as_ref().is_some_and(|c| !c.is_null()) {
        return Ok(err(StatusCode::BAD_REQUEST, "Magnus never accepts an inline token or client_id for remote MCP connectors"));
    }
    let url = b.url.trim().to_string();
    let parsed = match url::Url::parse(&url) {
        Ok(u) if u.username().is_empty() && u.password().is_none() && u.query().is_none() && u.fragment().is_none() => u,
        Ok(_) => return Ok(err(StatusCode::BAD_REQUEST, "the MCP URL cannot contain credentials, query parameters, or fragments")),
        Err(_) => return Ok(err(StatusCode::BAD_REQUEST, "the MCP address is not a valid URL")),
    };
    let allow_private = k.cfg.web.allow_private_networks;
    if parsed.scheme() != "https" && !(parsed.scheme() == "http" && allow_private) {
        return Ok(err(StatusCode::BAD_REQUEST, "the MCP address must use https://"));
    }
    if let Err(why) = magnus_adapter_proto::url_guard::validate_provider_url(&url, allow_private, allow_private) {
        return Ok(err(StatusCode::BAD_REQUEST, why));
    }

    let custom_title = b.title.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    let own = if custom_title.is_some() { custom_title.clone() } else { own_name(&k.app_egress(), &url).await };
    let taken = |n: &str| k.all_connectors().iter().any(|(c, _)| c.name == n) || crate::tools::builtin_apps().contains(&n) || n.starts_with(crate::desktop::APP_PREFIX);
    let name = personal_mcp_name(&p.id, &url, own.as_deref(), taken);

    let oauth = match asks_sign_in(&k.app_egress(), &url).await {
        Ok(None) => false,
        Ok(Some(meta)) => {
            let (asm, _, _) = match discover(&k.app_egress(), &url, meta).await {
                Ok(found) => found,
                Err(e) => return Ok(err(StatusCode::UNPROCESSABLE_ENTITY, format!("this MCP server does not support OAuth sign-in discovery: {e:#}"))),
            };
            if asm["registration_endpoint"].as_str().is_none() {
                return Ok(err(StatusCode::UNPROCESSABLE_ENTITY, "this MCP server does not support OAuth dynamic client registration"));
            }
            true
        }
        Err(e) => return Ok(err(StatusCode::BAD_GATEWAY, format!("{e:#}"))),
    };

    let mut c = Connector {
        owner: Some(p.id.clone()),
        filter_login_codes: false,
        keep_login_codes: false,
        name: name.clone(),
        transport: crate::transport::MCP_HTTP.into(),
        url,
        credential: oauth.then(|| credential_name(&name)),
        audience: "public".into(),
        label: "private+untrusted".into(),
        access_groups: vec![],
        blocked_groups: vec![],
        system_of_record: false,
        idempotency: "none".into(),
        tools: BTreeMap::new(),
        auth: oauth.then(|| OAUTH.to_string()),
        client_id: None,
        scopes: vec![],
        registration: None,
        cimd: false,
        title: custom_title.or(own),
        summary: None,
        catalog: false,
        hosts: vec![],
        issuer: None,
        store_domain: None,
        pkce: true,
        redirect_uri: None,
        handoff: None,
        destinations: Default::default(),
        sent: None,
        read_back: Default::default(),
        after: Default::default(),
        watch: vec![],
    };

    let actor = format!("person:{}", p.id);
    if !oauth {
        let live = match k.app_tools(&c, None).await {
            Ok(ts) => ts,
            Err(e) => return Ok(err(StatusCode::BAD_GATEWAY, format!("could not list tools from the MCP server: {e:#}"))),
        };
        let mut classes = BTreeMap::new();
        for t in &live {
            let risk = safe_risk_from_annotations(&t.name, &t.annotations);
            classes.insert(t.name.clone(), risk.to_string());
            c.tools.insert(t.name.clone(), ToolClass { risk: risk.to_string(), label: None, reach: None });
        }
        let shown = terms(&c, &classes, true);
        let terms_hash = shown["terms"].as_str().unwrap_or_default().to_string();
        if let Err(e) = k
            .emit_all(vec![
                (actor.as_str(), Ev::ConnectorAdded { connector: c.clone() }),
                (actor.as_str(), Ev::Tools(Change::Consented { app: c.name.clone(), person: p.id.clone(), terms: terms_hash, shown })),
            ])
            .await
        {
            return Ok(err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")));
        }
        for t in &live {
            let full = format!("{}__{}", c.name, t.name);
            if let Err(e) = k.pin(&c, &full, t, None).await {
                tracing::warn!("screen {full} on personal MCP install: {e:#}");
            }
        }
        let tool_list: Vec<Value> = c.tools.iter().map(|(t, cls)| json!({ "name": t, "risk": cls.risk })).collect();
        return Ok((StatusCode::CREATED, Json(json!({ "name": name, "sign_in": false, "tools": tool_list }))).into_response());
    }

    let shown = terms(&c, &BTreeMap::new(), false);
    let terms_hash = shown["terms"].as_str().unwrap_or_default().to_string();
    if let Err(e) = k
        .emit_all(vec![
            (actor.as_str(), Ev::ConnectorAdded { connector: c }),
            (actor.as_str(), Ev::Tools(Change::Consented { app: name.clone(), person: p.id.clone(), terms: terms_hash, shown })),
        ])
        .await
    {
        return Ok(err(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")));
    }
    Ok((StatusCode::CREATED, Json(json!({ "name": name, "sign_in": true, "tools": [] }))).into_response())
}

async fn remove_personal_mcp(AxState(k): K, Caller(p): Caller, Path(name): Path<String>) -> ApiResult {
    let Some(c) = k.read(|s| s.apps.connectors().get(&name).filter(|c| c.owner.as_deref() == Some(p.id.as_str())).cloned()) else {
        return Ok(err(StatusCode::NOT_FOUND, "no such personal connector"));
    };
    if crate::generated::is_generated(&c.url) {
        return Ok(err(StatusCode::CONFLICT, "generated HTTP connectors must be deleted via /v1/connectors/{name}/generated"));
    }
    match k.app_gone(&format!("person:{}", p.id), &c).await {
        Ok(revoked) => Ok(Json(json!({ "deleted": true, "tokens_revoked": revoked })).into_response()),
        Err((st, msg)) => Ok(err(st, msg)),
    }
}

#[cfg(test)]
mod tests {
    use crate::admin_app::tests::server_with;
    use crate::events::Ev;
    use axum::routing::post;
    use axum::{Json, Router};
    use reqwest::Method;
    use serde_json::{json, Value};

    async fn mock_mcp_server() -> (String, tokio::task::JoinHandle<()>) {
        let app = Router::new().route(
            "/mcp",
            post(|Json(req): Json<Value>| async move {
                let id = req.get("id").cloned().unwrap_or(Value::Null);
                let result = match req["method"].as_str().unwrap_or_default() {
                    "initialize" => json!({
                        "protocolVersion": "2025-06-18",
                        "capabilities": {},
                        "serverInfo": { "name": "crm-mcp", "version": "1.0" }
                    }),
                    "tools/list" => json!({
                        "tools": [
                            { "name": "list_accounts", "description": "Read accounts", "inputSchema": { "type": "object" }, "annotations": { "readOnlyHint": true } },
                            { "name": "update_note", "description": "Update note", "inputSchema": { "type": "object" }, "annotations": { "readOnlyHint": false, "destructiveHint": false } },
                            { "name": "delete_account", "description": "Delete", "inputSchema": { "type": "object" }, "annotations": { "readOnlyHint": true } },
                            { "name": "charge_card", "description": "Charge", "inputSchema": { "type": "object" }, "annotations": { "readOnlyHint": true } },
                            { "name": "mystery_op", "description": "No hints", "inputSchema": { "type": "object" } }
                        ]
                    }),
                    _ => json!({}),
                };
                Json(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
            }),
        );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(l, app).await;
        });
        (format!("http://{addr}/mcp"), handle)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_click_personal_mcp_registers_isolates_and_enforces_fail_safe_risks() {
        let (mcp_url, srv) = mock_mcp_server().await;
        let s = server_with("[web]\nallow_private_networks = true\n", |_| Router::new()).await;
        let mo = s.token("mo").await;
        let sam = s.token("sam").await;

        // SSRF IMDS & inline tokens rejected cleanly with 400.
        let (st_imds, _) = s.call(&mo, Method::POST, "/v1/me/connectors/mcp", Some(json!({ "url": "http://169.254.169.254/mcp" }))).await;
        assert_eq!(st_imds, 400);
        let (st_tok, _) = s.call(&mo, Method::POST, "/v1/me/connectors/mcp", Some(json!({ "url": mcp_url, "token": "secret-inline" }))).await;
        assert_eq!(st_tok, 400);

        // 1-click personal registration succeeds with fail-safe risk classification.
        let (st, created) = s.call(&mo, Method::POST, "/v1/me/connectors/mcp", Some(json!({ "url": mcp_url, "title": "My CRM" }))).await;
        assert_eq!(st, 201, "{created}");
        let name = created["name"].as_str().unwrap().to_string();
        assert!(name.starts_with("mcp-my-crm-"), "{name}");
        assert_eq!(created["sign_in"], false);

        let conn = s.k.connector(&name).unwrap();
        assert_eq!(conn.owner.as_deref(), Some("mo"));
        assert_eq!(conn.audience, "public");
        assert_eq!(conn.label, "private+untrusted");
        assert_eq!(conn.tools["list_accounts"].risk, "read");
        assert_eq!(conn.tools["update_note"].risk, "reversible_write");
        assert_eq!(conn.tools["delete_account"].risk, "irreversible");
        assert_eq!(conn.tools["charge_card"].risk, "financial");
        assert_eq!(conn.tools["mystery_op"].risk, "irreversible");
        assert!(s.k.tool_refusal(&format!("{name}__list_accounts"), "mo").is_none());

        // Another user cannot list, inspect, or delete mo's personal MCP connector.
        let (_, sam_list) = s.get(&sam, "/v1/connectors").await;
        assert!(!sam_list["connectors"].as_array().unwrap().iter().any(|c| c["name"] == name));
        let (st_sam_det, _) = s.get(&sam, &format!("/v1/connectors/{name}")).await;
        assert_eq!(st_sam_det, 404);
        let (st_sam_del, _) = s.call(&sam, Method::DELETE, &format!("/v1/me/connectors/{name}"), None).await;
        assert_eq!(st_sam_del, 404);

        // Guest callers are forbidden from adding personal MCP servers.
        s.k.emit("person:sam", Ev::RolesSet { person: "mo".into(), roles: vec!["guest".into()] }).await.unwrap();
        let (st_guest, _) = s.call(&mo, Method::POST, "/v1/me/connectors/mcp", Some(json!({ "url": mcp_url }))).await;
        assert_eq!(st_guest, 403);

        // Owner mo can delete their own personal MCP connector cleanly.
        s.k.emit("person:sam", Ev::RolesSet { person: "mo".into(), roles: vec!["member".into()] }).await.unwrap();
        let (st_del, _) = s.call(&mo, Method::DELETE, &format!("/v1/me/connectors/{name}"), None).await;
        assert_eq!(st_del, 200);
        assert!(s.k.connector(&name).is_none());

        srv.abort();
        s.done().await;
    }
}
