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
/// Most event IDs remembered at once while within the replay window.
const MAX_REMEMBERED_EVENTS: usize = 16_384;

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
    fn first_in(m: &mut HashMap<String, Instant>, id: &str, now: Instant, max: usize) -> bool {
        m.retain(|_, at| now.saturating_duration_since(*at) < EVENT_REMEMBERED_SECS);
        if !m.contains_key(id) && max > 0 {
            while m.len() >= max {
                let Some(oldest) = m.iter().min_by_key(|(_, at)| **at).map(|(k, _)| k.clone()) else { break };
                m.remove(&oldest);
            }
        }
        m.insert(id.to_string(), now).is_none()
    }

    /// Whether `id` is new: true once, then false while it is remembered.
    pub fn first(&self, id: &str) -> bool {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        Self::first_in(&mut m, id, Instant::now(), MAX_REMEMBERED_EVENTS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_caps_remembered_ids_at_max() {
        let mut m = HashMap::new();
        let t0 = Instant::now();
        assert!(Taken::first_in(&mut m, "e1", t0, 2));
        assert!(Taken::first_in(&mut m, "e2", t0 + Duration::from_secs(1), 2));
        assert!(!Taken::first_in(&mut m, "e2", t0 + Duration::from_secs(2), 2));
        assert_eq!(m.len(), 2);
        assert!(Taken::first_in(&mut m, "e3", t0 + Duration::from_secs(3), 2));
        assert_eq!(m.len(), 2);
        assert!(!m.contains_key("e1"), "oldest event ID should be evicted first");
    }
}
