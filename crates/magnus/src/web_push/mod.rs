//! Zero-PII Web Push subscription ledger, delivery sweep, and background worker.

pub mod crypto;
pub mod routes;

use crate::events::Ev;
use crate::forget::Erased;
use crate::kernel::Kernel;
use anyhow::Result;
use chrono::{DateTime, Utc};
use crypto::{encrypt_aes128gcm, VapidKeyPair, ZeroPiiPing};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Vault secret name storing the server's PKCS#8 P-256 VAPID keypair.
pub const VAPID_SECRET: &str = "web_push_vapid_pkcs8";
/// Default VAPID contact subject when `public_url` has an HTTPS origin without mailto.
pub const DEFAULT_VAPID_SUBJECT: &str = "mailto:notifications@magnus.local";
/// Maximum active browser push subscriptions allowed per person.
pub const MAX_SUBSCRIPTIONS_PER_PERSON: usize = 10;
/// Maximum allowed push endpoint URL length in characters.
pub const MAX_ENDPOINT_CHARS: usize = 2048;
/// Interval at which Web Push checks for newly opened blocking items.
pub const DELIVER_EVERY_SECS: Duration = Duration::from_secs(3);
/// Retry cooldown after a transient push delivery failure.
const PING_RETRY_COOLDOWN_SECS: i64 = 60;
const CONNECT_TIMEOUT_SECS: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT_SECS: Duration = Duration::from_secs(15);
const PUSH_TTL_SECS: u32 = 3600;

/// Event-sourced changes for browser Web Push subscriptions and ping marks.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum Change {
    Subscribed {
        person: String,
        id: String,
        #[serde(default)]
        endpoint: String,
        #[serde(default)]
        p256dh: Vec<u8>,
        #[serde(default)]
        auth: Vec<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        at: DateTime<Utc>,
    },
    Unsubscribed {
        person: String,
        id: String,
        at: DateTime<Utc>,
    },
    PingSent {
        person: String,
        item: String,
        at: DateTime<Utc>,
    },
}

/// Active Web Push subscription held in `State`.
#[derive(Clone, Debug, PartialEq)]
pub struct Subscription {
    pub id: String,
    pub person: String,
    pub endpoint: String,
    pub p256dh: Vec<u8>,
    pub auth: Vec<u8>,
    pub label: Option<String>,
    pub at: DateTime<Utc>,
}

/// Ledger of active Web Push subscriptions and already-pinged inbox items.
#[derive(Clone, Debug, Default)]
pub struct Ledger {
    subs: BTreeMap<String, Subscription>,
    pinged: BTreeSet<(String, String)>,
}

impl crate::forget::Forget for Ledger {
    fn forget(&mut self, who: &Erased) {
        self.subs.retain(|_, s| !who.is(&s.person));
        self.pinged.retain(|(p, i)| !who.is(p) && !who.items.contains(i));
    }
}

impl Ledger {
    pub fn apply(&mut self, c: &Change) {
        match c {
            Change::Subscribed { person, id, endpoint, p256dh, auth, label, at } => {
                if !endpoint.is_empty() && !p256dh.is_empty() && !auth.is_empty() {
                    self.subs.insert(
                        id.clone(),
                        Subscription {
                            id: id.clone(),
                            person: person.clone(),
                            endpoint: endpoint.clone(),
                            p256dh: p256dh.clone(),
                            auth: auth.clone(),
                            label: label.clone(),
                            at: *at,
                        },
                    );
                }
            }
            Change::Unsubscribed { person, id, .. } => {
                if self.subs.get(id).is_some_and(|s| &s.person == person) {
                    self.subs.remove(id);
                }
            }
            Change::PingSent { person, item, .. } => {
                self.pinged.insert((person.clone(), item.clone()));
            }
        }
    }

    pub fn for_person(&self, person: &str) -> Vec<Subscription> {
        let mut out: Vec<_> = self.subs.values().filter(|s| s.person == person).cloned().collect();
        out.sort_by_key(|s| s.at);
        out
    }

    pub fn subscription(&self, person: &str, id: &str) -> Option<&Subscription> {
        self.subs.get(id).filter(|s| s.person == person)
    }

    pub fn was_pinged(&self, person: &str, item: &str) -> bool {
        self.pinged.contains(&(person.to_string(), item.to_string()))
    }

    pub fn people_with_subs(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        for s in self.subs.values() {
            seen.insert(s.person.clone());
        }
        seen.into_iter().collect()
    }

    pub fn active_subscription_count(&self) -> usize {
        self.subs.len()
    }

    pub fn pinged_count(&self) -> usize {
        self.pinged.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryOutcome {
    Delivered,
    Gone,
    TransientError,
}

/// Read or generate and store the server's persistent VAPID keypair.
pub fn vapid_keypair(k: &Kernel) -> Result<VapidKeyPair> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sec) = k.vault.get(VAPID_SECRET)? {
        let bytes = hex::decode(sec.expose().trim())?;
        return VapidKeyPair::from_pkcs8(&bytes);
    }
    let pkcs8 = VapidKeyPair::generate_pkcs8()?;
    k.vault.put(VAPID_SECRET, &hex::encode(&pkcs8))?;
    VapidKeyPair::from_pkcs8(&pkcs8)
}

fn vapid_subject(k: &Kernel) -> String {
    if let Some(u) = &k.cfg.server.public_url {
        if let Ok(parsed) = url::Url::parse(u.as_str()) {
            if let Some(host) = parsed.host_str() {
                return format!("mailto:notifications@{host}");
            }
        }
    }
    DEFAULT_VAPID_SUBJECT.into()
}

/// Encrypt `ping` as Zero-PII `aes128gcm` and send to `sub` via SSRF-checked `Egress`.
pub async fn send_ping(k: &Kernel, sub: &Subscription, ping: &ZeroPiiPing, now: DateTime<Utc>) -> Result<DeliveryOutcome> {
    let keypair = vapid_keypair(k)?;
    let auth_header = keypair.authorization_header(&sub.endpoint, &vapid_subject(k), now.timestamp())?;
    let json_bytes = serde_json::to_vec(ping)?;
    let encrypted = encrypt_aes128gcm(&sub.p256dh, &sub.auth, &json_bytes)?;

    let egress = crate::egress_client::Egress::new(k.cfg.web.allow_private_networks, CONNECT_TIMEOUT_SECS, REQUEST_TIMEOUT_SECS);
    let resp = egress
        .send(reqwest::Method::POST, &sub.endpoint, |req| {
            req.header("content-encoding", "aes128gcm")
                .header("content-type", "application/octet-stream")
                .header("ttl", PUSH_TTL_SECS.to_string())
                .header("urgency", "high")
                .header("authorization", auth_header.as_str())
                .body(encrypted.clone())
        })
        .await;

    match resp {
        Ok(r) if r.status().is_success() => Ok(DeliveryOutcome::Delivered),
        Ok(r) if matches!(r.status(), StatusCode::GONE | StatusCode::NOT_FOUND) => Ok(DeliveryOutcome::Gone),
        Ok(r) => {
            tracing::warn!("web_push: endpoint {} returned HTTP {}", routes::endpoint_host(&sub.endpoint), r.status());
            Ok(DeliveryOutcome::TransientError)
        }
        Err(e) => {
            tracing::warn!("web_push: delivery to {} failed: {e:#}", routes::endpoint_host(&sub.endpoint));
            Ok(DeliveryOutcome::TransientError)
        }
    }
}

type CooldownMap = BTreeMap<(String, String), DateTime<Utc>>;

/// Sweep open blocking approvals/gates and emit encrypted Zero-PII Web Push pings.
pub async fn sweep(k: &Arc<Kernel>, now: DateTime<Utc>) {
    static COOLDOWN: OnceLock<Mutex<CooldownMap>> = OnceLock::new();
    let people = k.read(|s| s.web_push.people_with_subs());
    for person in people {
        let subs = k.read(|s| s.web_push.for_person(&person));
        if subs.is_empty() {
            continue;
        }
        let earliest = subs.iter().map(|s| s.at).min().unwrap_or(now);
        let items: Vec<(String, usize)> = k.read(|s| {
            let prefs = s.identity.preferences_of(&person).cloned().unwrap_or(serde_json::Value::Null);
            if prefs.get("notify_blocking").and_then(serde_json::Value::as_bool) == Some(false) {
                return Vec::new();
            }
            let st = crate::proactive::settings(&k.cfg.proactive, &prefs);
            if crate::proactive::quiet_ends_at(now, st.tz, st.quiet).is_some() {
                return Vec::new();
            }
            let mut due: Vec<_> = s
                .inbox
                .items()
                .values()
                .filter(|i| i.person == person && i.resolution.is_none() && i.created_at >= earliest)
                .filter(|i| i.kind == "approval" || i.kind == "workflow_gate" || i.kind == "interrupt" || crate::inbox::blocking(s, i))
                .collect();
            let pending_count = due.len();
            due.sort_by_key(|i| i.created_at);
            due.into_iter().filter(|i| !s.web_push.was_pinged(&person, &i.id)).map(|i| (i.id.clone(), pending_count)).collect()
        });
        for (item_id, pending) in items {
            let in_cooldown = COOLDOWN
                .get_or_init(|| Mutex::new(BTreeMap::new()))
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&(person.clone(), item_id.clone()))
                .is_some_and(|at| now.signed_duration_since(*at).num_seconds() < PING_RETRY_COOLDOWN_SECS);
            if in_cooldown {
                continue;
            }
            let ping = ZeroPiiPing::approval(&item_id, pending);
            let mut delivered = 0usize;
            for sub in &subs {
                match send_ping(k, sub, &ping, now).await {
                    Ok(DeliveryOutcome::Delivered) => delivered += 1,
                    Ok(DeliveryOutcome::Gone) => {
                        let ev = Ev::WebPush(Change::Unsubscribed { person: person.clone(), id: sub.id.clone(), at: now });
                        let _ = k.emit(&format!("person:{person}"), ev).await;
                    }
                    Ok(DeliveryOutcome::TransientError) | Err(_) => {}
                }
            }
            if delivered > 0 {
                let ev = Ev::WebPush(Change::PingSent { person: person.clone(), item: item_id, at: now });
                let _ = k.emit(&format!("person:{person}"), ev).await;
            } else {
                let mut cd = COOLDOWN.get_or_init(|| Mutex::new(BTreeMap::new())).lock().unwrap_or_else(|e| e.into_inner());
                cd.retain(|_, at| now.signed_duration_since(*at).num_seconds() < PING_RETRY_COOLDOWN_SECS);
                cd.insert((person.clone(), item_id), now);
            }
        }
    }
}

pub fn router() -> axum::Router<Arc<Kernel>> {
    routes::router()
}

pub fn schedule(k: Arc<Kernel>) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(DELIVER_EVERY_SECS);
        loop {
            tick.tick().await;
            sweep(&k, Utc::now()).await;
        }
    });
}

#[cfg(test)]
#[path = "web_push_tests.rs"]
mod tests;
