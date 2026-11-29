//! Whether a request is Slack's: its signature (`v0=` and the HMAC-SHA256
//! of `v0:<timestamp>:<body>` under the app's signing secret) matches, and
//! it was signed within `REQUEST_MAX_AGE_SECS`, so a recorded request
//! cannot be sent again later. An event Slack sends again (it retries when
//! an answer is slow) is taken once.

use axum::http::HeaderMap;
use hmac::{Hmac, Mac};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How old a signed request may be, in seconds: Slack's own advice.
pub const REQUEST_MAX_AGE_SECS: i64 = 5 * 60;
/// How long an event's id is remembered, so a retry of it is not run again.
pub const EVENT_REMEMBERED_SECS: Duration = Duration::from_secs(60 * 60);

/// Why a request was refused, if it was.
pub fn refused(secret: &str, headers: &HeaderMap, body: &[u8], now: i64) -> Option<&'static str> {
    let header = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).map(str::trim);
    let Some(ts) = header("x-slack-request-timestamp").and_then(|t| t.parse::<i64>().ok()) else { return Some("no timestamp") };
    if (now - ts).abs() > REQUEST_MAX_AGE_SECS {
        return Some("too old");
    }
    let Some(sig) = header("x-slack-signature").and_then(|s| s.strip_prefix("v0=")).and_then(|h| hex::decode(h).ok()) else {
        return Some("no signature");
    };
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()) else { return Some("no signing secret") };
    mac.update(format!("v0:{ts}:").as_bytes());
    mac.update(body);
    // Compared in constant time.
    mac.verify_slice(&sig).is_err().then_some("bad signature")
}

/// The signature Slack would send for `body` at `ts`, for tests and the
/// fake Slack.
pub fn sign(secret: &str, ts: i64, body: &[u8]) -> String {
    let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()) else { return String::new() };
    mac.update(format!("v0:{ts}:").as_bytes());
    mac.update(body);
    format!("v0={}", hex::encode(mac.finalize().into_bytes()))
}

/// The events taken lately, by id.
#[derive(Default)]
pub struct Taken(Mutex<HashMap<String, Instant>>);

impl Taken {
    /// Whether `id` is new: true once, then false while it is remembered.
    pub fn first(&self, id: &str) -> bool {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, at| at.elapsed() < EVENT_REMEMBERED_SECS);
        m.insert(id.to_string(), Instant::now()).is_none()
    }
}
