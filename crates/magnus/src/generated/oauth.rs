//! Authorization Code + PKCE sign-in flow for declarative generated HTTP
//! connectors (`AuthKind::OAuth2Pkce`), backed by the standard `SignInStore`
//! so token refresh, disconnect, and kill-switch revocation work uniformly.

use super::schema::{AuthKind, Definition};
use crate::api::err;
use crate::connectors::sign_in::{fresh_tokens, granted, Client};
use crate::connectors::{AccountRef, MAX_OAUTH_RESPONSE_BYTES};
use crate::egress_client::read_bounded_json;
use crate::extract::{Body, Caller};
use crate::kernel::Kernel;
use crate::oauth::{challenge, loopback, random};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const PENDING_OAUTH_TTL_SECS: Duration = Duration::from_secs(15 * 60);
const MAX_PENDING_GEN_OAUTH: usize = 512;

struct PendingGenOAuth {
    person: String,
    connector: String,
    verifier: String,
    redirect_uri: String,
    client_id: String,
    token_url: String,
    resource: String,
    created_at: Instant,
}

fn pending_store() -> &'static Mutex<HashMap<String, PendingGenOAuth>> {
    static PENDING: OnceLock<Mutex<HashMap<String, PendingGenOAuth>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BeginOAuth {
    redirect_uri: String,
    #[serde(default)]
    client_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompleteOAuth {
    state: String,
    code: String,
}

fn valid_redirect(k: &Kernel, redirect_uri: &str) -> Result<String, String> {
    let trimmed = redirect_uri.trim();
    if trimmed.is_empty() {
        return Err("redirect_uri is required".into());
    }
    if loopback(trimmed).is_ok() {
        return Ok(trimmed.to_string());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| "redirect_uri is not a valid URL".to_string())?;
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err("redirect_uri cannot contain credentials or a fragment".into());
    }
    if let Some(pub_url) = k.cfg.server.public_url.as_ref() {
        if let Ok(pub_parsed) = url::Url::parse(&pub_url.join("/")) {
            if parsed.origin() == pub_parsed.origin() {
                return Ok(trimmed.to_string());
            }
        }
    }
    Err("redirect_uri must be a loopback callback or on this server's public_url origin".into())
}

pub(super) async fn begin(State(k): State<Arc<Kernel>>, Caller(p): Caller, Path(name): Path<String>, Body(b): Body<BeginOAuth>) -> Response {
    if k.read(|s| s.vault.kill_switch()) {
        return err(StatusCode::CONFLICT, "the kill switch is engaged");
    }
    let Some(c) = k.connector(&name).filter(|c| super::is_generated(&c.url) && crate::policy::may_use_app(&p, c)) else {
        return err(StatusCode::NOT_FOUND, "no such generated connector");
    };
    let Some(def) = Definition::decoded(&c.url) else {
        return err(StatusCode::BAD_REQUEST, "connector definition cannot be read");
    };
    let AuthKind::OAuth2Pkce { authorize_url, token_url, scopes, client_id } = def.effective_auth() else {
        return err(StatusCode::BAD_REQUEST, "this generated connector does not use OAuth2 PKCE");
    };
    let allow_private = k.cfg.web.allow_private_networks;
    if let Err(why) = magnus_adapter_proto::url_guard::validate_provider_url(&authorize_url, allow_private, allow_private)
        .and_then(|_| magnus_adapter_proto::url_guard::validate_provider_url(&token_url, allow_private, allow_private))
    {
        return err(StatusCode::BAD_REQUEST, why);
    }
    let client_id = b.client_id.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from).or(client_id).unwrap_or_default();
    if client_id.is_empty() {
        return err(StatusCode::BAD_REQUEST, "client_id is required to begin OAuth2 sign-in");
    }
    let redirect_uri = match valid_redirect(&k, &b.redirect_uri) {
        Ok(u) => u,
        Err(why) => return err(StatusCode::BAD_REQUEST, why),
    };
    let mut auth_url = match url::Url::parse(&authorize_url) {
        Ok(u) => u,
        Err(_) => return err(StatusCode::BAD_REQUEST, "invalid authorize_url"),
    };

    let state = random();
    let verifier = random();
    let code_challenge = challenge(&verifier);
    {
        let mut qp = auth_url.query_pairs_mut();
        qp.append_pair("response_type", "code");
        qp.append_pair("client_id", &client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("state", &state);
        qp.append_pair("code_challenge", &code_challenge);
        qp.append_pair("code_challenge_method", "S256");
        if !scopes.is_empty() {
            qp.append_pair("scope", &scopes.join(" "));
        }
    }

    let now = Instant::now();
    {
        let mut guard = pending_store().lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, v| now.saturating_duration_since(v.created_at) < PENDING_OAUTH_TTL_SECS);
        if guard.len() >= MAX_PENDING_GEN_OAUTH {
            if let Some(oldest) = guard.iter().min_by_key(|(_, v)| v.created_at).map(|(k, _)| k.clone()) {
                guard.remove(&oldest);
            }
        }
        guard.insert(state.clone(), PendingGenOAuth { person: p.id, connector: name, verifier, redirect_uri, client_id, token_url, resource: def.base_url, created_at: now });
    }

    Json(json!({ "authorize_url": auth_url.to_string(), "state": state })).into_response()
}

pub(super) async fn complete(State(k): State<Arc<Kernel>>, Caller(p): Caller, Path(name): Path<String>, Body(b): Body<CompleteOAuth>) -> Response {
    let state = b.state.trim();
    let code = b.code.trim();
    if state.is_empty() || code.is_empty() {
        return err(StatusCode::BAD_REQUEST, "state and code are required");
    }
    let Some(c) = k.connector(&name).filter(|c| super::is_generated(&c.url) && crate::policy::may_use_app(&p, c)) else {
        return err(StatusCode::NOT_FOUND, "no such generated connector");
    };

    let entry = {
        let mut guard = pending_store().lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        guard.retain(|_, v| now.saturating_duration_since(v.created_at) < PENDING_OAUTH_TTL_SECS);
        match guard.get(state) {
            Some(v) if v.person == p.id && v.connector == name => guard.remove(state),
            _ => None,
        }
    };
    let Some(pending) = entry else {
        return err(StatusCode::BAD_REQUEST, "unknown or expired OAuth state");
    };

    let form = [
        ("grant_type", "authorization_code".to_string()),
        ("code", code.to_string()),
        ("redirect_uri", pending.redirect_uri),
        ("client_id", pending.client_id.clone()),
        ("code_verifier", pending.verifier),
    ];
    let resp = match crate::token_endpoint::post(&k.app_egress(), &pending.token_url, &form).await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::BAD_GATEWAY, format!("could not reach token endpoint: {e:#}")),
    };
    if !resp.status().is_success() {
        let status = resp.status();
        let txt = crate::egress_client::read_prefix_text(resp, 512).await;
        return err(StatusCode::BAD_GATEWAY, format!("token endpoint returned HTTP {status}: {txt}"));
    }
    let body = match read_bounded_json::<serde_json::Value>(resp, MAX_OAUTH_RESPONSE_BYTES).await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_GATEWAY, format!("invalid token response: {e:#}")),
    };
    let grant = match granted(&body) {
        Ok(g) => g,
        Err(why) => return err(StatusCode::BAD_GATEWAY, why),
    };

    let client =
        Client { token_endpoint: pending.token_url, revocation_endpoint: None, client_id: pending.client_id, client_secret: None, resource: pending.resource, relay: None };
    let tokens = fresh_tokens(grant, client);
    let encoded = match serde_json::to_string(&tokens) {
        Ok(s) => s,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, format!("serialize tokens: {e}")),
    };
    let vault_name = AccountRef::primary(&p.id).name(&c.name);
    if let Err(e) = k.connecting.store.replace(&k.vault, &vault_name, &encoded) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("store tokens: {e:#}"));
    }
    StatusCode::NO_CONTENT.into_response()
}
