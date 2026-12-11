//! Authenticated Web Push subscription management and test ping routes.
//! All endpoints enforce strict caller ownership and redact endpoint/key
//! credentials on read.

use super::crypto::{ZeroPiiPing, AUTH_SECRET_LEN, P256_PUBLIC_LEN};
use super::{send_ping, vapid_keypair, Change, DeliveryOutcome, MAX_ENDPOINT_CHARS, MAX_SUBSCRIPTIONS_PER_PERSON};
use crate::api_error::{refuse, ApiResult};
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::{new_id, Kernel};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use base64::{
    engine::general_purpose::{STANDARD as B64_STD, URL_SAFE as B64_URL_PAD, URL_SAFE_NO_PAD as B64_URL},
    Engine,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::net::IpAddr;
use std::sync::Arc;

type K = State<Arc<Kernel>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubscribeReq {
    endpoint: String,
    keys: SubscribeKeys,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubscribeKeys {
    p256dh: String,
    auth: String,
}

#[derive(Serialize)]
struct SubscriptionView {
    id: String,
    endpoint_host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    created_at: chrono::DateTime<Utc>,
}

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/push/vapid-key", get(vapid_key))
        .route("/v1/push/subscriptions", get(list_subs).post(subscribe))
        .route("/v1/push/subscriptions/{id}", delete(unsubscribe))
        .route("/v1/push/test", post(test_push))
}

pub(crate) fn endpoint_host(raw: &str) -> String {
    url::Url::parse(raw).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_else(|| "unknown".into())
}

fn decode_b64_flexible(raw: &str) -> Result<Vec<u8>, ()> {
    let trimmed = raw.trim();
    B64_URL.decode(trimmed).or_else(|_| B64_URL_PAD.decode(trimmed)).or_else(|_| B64_STD.decode(trimmed)).map_err(|_| ())
}

pub(crate) fn validate_endpoint(allow_private: bool, raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_ENDPOINT_CHARS {
        return Err("invalid push endpoint length");
    }
    let u = url::Url::parse(trimmed).map_err(|_| "push endpoint is not a valid URL")?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err("push endpoint must not contain credentials");
    }
    let host = u.host_str().ok_or("push endpoint has no host")?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let is_loopback = bare == "localhost" || bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    match u.scheme() {
        "https" => {}
        "http" if allow_private && is_loopback => {}
        _ => return Err("push endpoint must use https://"),
    }
    if !allow_private {
        if let Ok(ip) = bare.parse::<IpAddr>() {
            if crate::net_guard::is_non_public_ip(ip) {
                return Err("push endpoint resolves to a non-public address");
            }
        }
    }
    Ok(trimmed.to_string())
}

async fn vapid_key(State(k): K, Caller(_): Caller) -> ApiResult {
    let kp = vapid_keypair(&k)?;
    Ok(Json(json!({ "public_key": kp.public_key_b64url(), "enabled": true })).into_response())
}

async fn list_subs(State(k): K, Caller(p): Caller) -> ApiResult {
    let subs: Vec<SubscriptionView> = k
        .read(|s| s.web_push.for_person(&p.id))
        .into_iter()
        .map(|sub| SubscriptionView { id: sub.id, endpoint_host: endpoint_host(&sub.endpoint), label: sub.label, created_at: sub.at })
        .collect();
    Ok(Json(json!({ "subscriptions": subs })).into_response())
}

async fn subscribe(State(k): K, Caller(p): Caller, Json(req): Json<SubscribeReq>) -> ApiResult {
    let endpoint = match validate_endpoint(k.cfg.web.allow_private_networks, &req.endpoint) {
        Ok(e) => e,
        Err(why) => return refuse(StatusCode::BAD_REQUEST, why),
    };
    let Ok(p256dh) = decode_b64_flexible(&req.keys.p256dh) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid p256dh key encoding");
    };
    if p256dh.len() != P256_PUBLIC_LEN || p256dh[0] != 0x04 {
        return refuse(StatusCode::BAD_REQUEST, "p256dh must be a 65-byte uncompressed P-256 public key");
    }
    let Ok(auth) = decode_b64_flexible(&req.keys.auth) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid auth secret encoding");
    };
    if auth.len() != AUTH_SECRET_LEN {
        return refuse(StatusCode::BAD_REQUEST, "auth must be 16 random bytes");
    }
    let label = req.label.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(64).collect::<String>());
    let now = Utc::now();
    let actor = format!("person:{}", p.id);
    let existing = k.read(|s| s.web_push.for_person(&p.id));
    let reused_id = existing.iter().find(|s| s.endpoint == endpoint).map(|s| s.id.clone());
    let id = reused_id.clone().unwrap_or_else(|| new_id("wps"));

    let mut evs: Vec<(&str, Ev)> = Vec::new();
    if reused_id.is_none() && existing.len() >= MAX_SUBSCRIPTIONS_PER_PERSON {
        let to_drop = existing.len() - MAX_SUBSCRIPTIONS_PER_PERSON + 1;
        for old in existing.iter().take(to_drop) {
            evs.push((actor.as_str(), Ev::WebPush(Change::Unsubscribed { person: p.id.clone(), id: old.id.clone(), at: now })));
        }
    }
    evs.push((actor.as_str(), Ev::WebPush(Change::Subscribed { person: p.id.clone(), id: id.clone(), endpoint: endpoint.clone(), p256dh, auth, label: label.clone(), at: now })));
    k.emit_all(evs).await?;
    Ok(Json(json!({ "id": id, "endpoint_host": endpoint_host(&endpoint), "label": label })).into_response())
}

async fn unsubscribe(State(k): K, Caller(p): Caller, Path(id): Path<String>) -> ApiResult {
    let owned = k.read(|s| s.web_push.subscription(&p.id, &id).is_some());
    if !owned {
        return refuse(StatusCode::NOT_FOUND, "subscription not found");
    }
    let ev = Ev::WebPush(Change::Unsubscribed { person: p.id.clone(), id, at: Utc::now() });
    k.emit(&format!("person:{}", p.id), ev).await?;
    Ok(Json(json!({ "deleted": true })).into_response())
}

async fn test_push(State(k): K, Caller(p): Caller) -> ApiResult {
    let now = Utc::now();
    let subs = k.read(|s| s.web_push.for_person(&p.id));
    let pending = k.read(|s| {
        s.inbox
            .items()
            .values()
            .filter(|i| i.person == p.id && i.resolution.is_none() && (i.kind == "approval" || i.kind == "workflow_gate" || crate::inbox::blocking(s, i)))
            .count()
    });
    let ping = ZeroPiiPing::test_ping(pending);
    let mut sent = 0usize;
    let mut removed = 0usize;
    let mut failed = 0usize;
    for sub in &subs {
        match send_ping(&k, sub, &ping, now).await {
            Ok(DeliveryOutcome::Delivered) => sent += 1,
            Ok(DeliveryOutcome::Gone) => {
                removed += 1;
                let ev = Ev::WebPush(Change::Unsubscribed { person: p.id.clone(), id: sub.id.clone(), at: now });
                let _ = k.emit(&format!("person:{}", p.id), ev).await;
            }
            Ok(DeliveryOutcome::TransientError) | Err(_) => failed += 1,
        }
    }
    Ok(Json(json!({ "sent": sent, "removed": removed, "failed": failed })).into_response())
}
