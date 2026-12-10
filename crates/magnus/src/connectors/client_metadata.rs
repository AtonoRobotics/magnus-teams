//! Signing in with a client ID metadata document
//! (draft-ietf-oauth-client-id-metadata-document; MCP authorization,
//! "Client ID Metadata Documents"; decisions/2026-11-29-shopify-client-metadata.md).
//!
//! A provider that registers no clients can take an https address as the
//! client ID: the address of a JSON document saying who the client is and
//! where its sign-ins come back to. This server publishes its own at
//! `DOCUMENT_PATH` on its public address, built from the config, and a
//! connector with `registration = "cimd"` signs in with that address as
//! its client ID, with PKCE and no secret.
//!
//! The one redirect the document names is this server's `CALLBACK_PATH`.
//! The provider sends the browser there with the code, and the callback
//! hands the answer on, unchanged, to where the sign-in was started: the
//! desktop app's loopback address, or this server's `/connected` page in a
//! browser. The person's own session finishes it there, as every other
//! sign-in is finished, so a code that comes back here finishes nobody
//! else's sign-in.

use crate::kernel::Kernel;
use crate::public_url::PublicUrl;
use anyhow::{bail, Result};
use axum::extract::{RawQuery, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

/// Where the document is served on the server's public address. Its full
/// address is the client ID.
pub const DOCUMENT_PATH: &str = "/v1/connections/client-metadata.json";
/// Where a provider sends the browser back to, the document's one redirect.
pub const CALLBACK_PATH: &str = "/v1/connections/callback";
/// Reached from the internet with no device certificate and no session:
/// the provider fetches the document, and the person's browser comes back
/// to the callback, which only hands an answer on to a sign-in waiting for it.
pub const PUBLIC_PATHS: [(&str, &str); 2] = [("GET", DOCUMENT_PATH), ("GET", CALLBACK_PATH)];
/// How long a provider may keep the document before fetching it again.
pub const DOCUMENT_CACHE_SECS: u64 = 3600;

/// This server's client ID: the document's own address.
pub fn client_id(public: &PublicUrl) -> String {
    public.join(DOCUMENT_PATH)
}

/// The redirect every sign-in with the document sends.
pub fn callback(public: &PublicUrl) -> String {
    public.join(CALLBACK_PATH)
}

/// The document: who Magnus is, its one redirect, and that it signs in as
/// a public client (no secret, so PKCE), with refresh tokens.
pub fn document(public: &PublicUrl) -> Value {
    json!({
        "client_id": client_id(public),
        "client_name": "Magnus",
        "client_uri": public.as_str(),
        "redirect_uris": [callback(public)],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    })
}

impl Kernel {
    /// The client ID and redirect a sign-in to `c` sends, for a connector
    /// that signs in with the document: only on a server with a public
    /// address, with PKCE, at an authorization server that says it takes
    /// a document.
    pub(crate) fn cimd_client(&self, c: &crate::config::Connector, asm: &Value, shown: &str) -> Result<(String, String)> {
        let Some(public) = self.cfg.server.public_url.as_ref() else {
            bail!("{shown} cannot be connected on this server yet: it has no public address for its sign-in to come back to");
        };
        if !c.pkce {
            bail!("{shown} signs in with no secret, so it needs PKCE");
        }
        if asm["client_id_metadata_document_supported"] != true {
            bail!("{shown}'s authorization server does not take a client ID metadata document");
        }
        Ok((client_id(public), callback(public)))
    }
}

pub(crate) fn router() -> Router<Arc<Kernel>> {
    Router::new().route(DOCUMENT_PATH, get(served)).route(CALLBACK_PATH, get(came_back))
}

/// The document, to anyone: it names nothing secret. Without a public
/// address there is no client ID, and nothing is served.
async fn served(State(k): State<Arc<Kernel>>) -> Response {
    let Some(public) = k.cfg.server.public_url.as_ref() else { return StatusCode::NOT_FOUND.into_response() };
    let mut r = Json(document(public)).into_response();
    if let Ok(v) = HeaderValue::from_str(&format!("public, max-age={DOCUMENT_CACHE_SECS}")) {
        r.headers_mut().insert(header::CACHE_CONTROL, v);
    }
    r
}

/// The provider's browser comes back here. A sign-in waiting for this
/// answer is handed it at the address it was started from; anything else
/// is an empty 404. A store's answer is handed on only once its signature
/// and its store are checked (`store`); otherwise the sign-in is told why,
/// with no code. The code is not logged or kept.
async fn came_back(State(k): State<Arc<Kernel>>, RawQuery(raw): RawQuery) -> Response {
    let raw = raw.unwrap_or_default();
    let q: Vec<(String, String)> = url::form_urlencoded::parse(raw.as_bytes()).into_owned().collect();
    let field = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let state = field("state").unwrap_or_default();
    let Some(to) = k.connecting.sign_ins.hand_on(state) else { return StatusCode::NOT_FOUND.into_response() };
    let mut answer = super::sign_in::Answer { state, code: field("code"), iss: field("iss"), error: field("error"), error_description: field("error_description") };
    if let Some((store, secret)) = k.connecting.sign_ins.store_of(state) {
        match super::store::answer_problem(&raw, &store, secret.as_deref()) {
            None => {
                if let Some(code) = answer.code.filter(|c| !c.is_empty()) {
                    k.connecting.sign_ins.mark_signed(state, code);
                } else {
                    tracing::warn!("a sign-in to {store} came back without a code");
                    answer = super::sign_in::Answer {
                        state,
                        code: None,
                        iss: None,
                        error: Some("access_denied"),
                        error_description: Some("the store's answer carried no authorization code"),
                    };
                }
            }
            Some(why) => {
                tracing::warn!("a sign-in to {store} came back refused: {why}");
                answer = super::sign_in::Answer { state, code: None, iss: None, error: Some("access_denied"), error_description: Some(why) };
            }
        }
    }
    super::sign_in::send_on(&answer.at(&to))
}

#[cfg(test)]
#[path = "client_metadata_tests.rs"]
mod tests;
