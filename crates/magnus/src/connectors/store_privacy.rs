//! A per-store app's privacy webhooks: Shopify's mandatory compliance
//! topics (decisions/2026-11-29-shopify-privacy-webhooks.md).
//!
//! Shopify posts `customers/data_request`, `customers/redact` and
//! `shop/redact` to the one address the app names. Each is signed with the
//! app's secret: `X-Shopify-Hmac-Sha256` is the base64 HMAC-SHA256 of the
//! body. Magnus keeps nothing about a store's customers: its tools ask for
//! no customer, and its analytics drop what names one. So a customer's
//! request is answered and recorded in the audit, without the customer's
//! details. A store's redaction comes 48 hours after the store removes the
//! app. It ends every sign-in to that store, which is all Magnus keeps of it.

use crate::config::Connector;
use crate::events::{AdminActionPayload, Ev};
use crate::kernel::Kernel;
use anyhow::Result;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::Router;
use base64::Engine;
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use std::sync::Arc;

/// Where a store's app posts its privacy webhooks.
pub const PRIVACY_PATH: &str = "/v1/connections/store-privacy";
/// Reached from the internet with no device certificate and no session:
/// every request is checked against the app's own secret.
pub const PUBLIC_PATHS: [(&str, &str); 1] = [("POST", PRIVACY_PATH)];
/// Who the audit says acted.
pub const ACTOR: &str = "kernel:store-privacy";
/// The audit entry's action.
pub const ACTION: &str = "store_privacy_request";
/// The topics answered; another is acknowledged and nothing is done.
const TOPICS: [&str; 3] = ["customers/data_request", "customers/redact", "shop/redact"];
/// The topic that ends a store's sign-ins.
const STORE_GONE: &str = "shop/redact";

pub(crate) fn router() -> Router<Arc<Kernel>> {
    Router::new().route(PRIVACY_PATH, post(posted))
}

/// Whether `body` is signed with `secret`: `given` is the base64 of its
/// HMAC-SHA256, compared in constant time.
pub(crate) fn signed(body: &[u8], given: &str, secret: &str) -> bool {
    let Ok(given) = base64::engine::general_purpose::STANDARD.decode(given.trim()) else { return false };
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()) else { return false };
    mac.update(body);
    mac.verify_slice(&given).is_ok()
}

/// A webhook. Anything unsigned is refused (401), which is what Shopify
/// checks an app for. A signed one is answered with 200 once it is done.
/// Shopify sends it again after any other answer.
async fn posted(State(k): State<Arc<Kernel>>, headers: HeaderMap, body: Bytes) -> StatusCode {
    let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
    let given = header("x-shopify-hmac-sha256");
    let signer = k.all_connectors().into_iter().map(|(c, _)| c).find(|c| c.store_domain.is_some() && k.app_secret(c).is_some_and(|s| signed(&body, &given, &s)));
    let Some(c) = signer else { return StatusCode::UNAUTHORIZED };
    let topic = header("x-shopify-topic");
    if !TOPICS.contains(&topic.as_str()) {
        return StatusCode::OK;
    }
    let Ok(v) = serde_json::from_slice::<Value>(&body) else { return StatusCode::BAD_REQUEST };
    let store = c.store_domain.as_deref().zip(v["shop_domain"].as_str()).and_then(|(domain, shop)| crate::brokered::store_host(domain, shop));
    let Some(store) = store else { return StatusCode::BAD_REQUEST };
    match k.store_privacy(&c, &store, &topic, &v).await {
        Ok(()) => {
            if topic == STORE_GONE {
                let kernel = k.clone();
                tokio::spawn(async move {
                    if let Err(e) = kernel.scrub_backups().await {
                        tracing::error!("scrubbing redacted store secrets from backups: {e:#}");
                    }
                });
            }
            StatusCode::OK
        }
        Err(e) => {
            tracing::warn!("{topic} for {store}: {e:#}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

impl Kernel {
    /// The secret of the app `c` signs in with, when it is set here.
    fn app_secret(&self, c: &Connector) -> Option<String> {
        crate::registrations::client(&self.vault, c.registration.as_deref()?).ok()?.1
    }

    /// Act on a store's privacy request and record it. A store gone ends
    /// every sign-in to it locally and records those vault entries for
    /// backup scrubbing. A customer's request finds nothing kept.
    pub(crate) async fn store_privacy(&self, c: &Connector, store: &str, topic: &str, v: &Value) -> Result<()> {
        let mut ended = 0;
        let mut secret_names = vec![];
        if topic == STORE_GONE {
            for (app, account) in self.connecting.store.sign_ins(&self.vault, Some(&c.name), None)? {
                if self.connection_store(&app, &account).as_deref() == Some(store) {
                    let vault_name = account.name(&app);
                    if self.disconnect_local(&app, &account, ACTOR, "removed at store (shop/redact)").await? {
                        secret_names.push(vault_name);
                        ended += 1;
                    }
                }
            }
            self.note_erased_secrets(&secret_names);
        }
        let after = json!({ "topic": topic, "request": v["data_request"]["id"], "sign_ins_ended": ended, "customer_data_kept": false });
        let ev = Ev::AdminAction(AdminActionPayload {
            admin: "kernel".into(),
            name: "Magnus".into(),
            action: ACTION.into(),
            target: Some(store.to_string()),
            source: Some(c.name.clone()),
            before: None,
            after: Some(after),
        });
        self.emit(ACTOR, ev).await?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "store_privacy_tests.rs"]
mod tests;
