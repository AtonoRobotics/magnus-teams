//! The Admin section's guard: the signed-in person must be an owner or admin,
//! and a change needs a step-up no older than [`ADMIN_STEP_UP_SECONDS`]
//! (spec rev 141, Administration). See the module documentation in `mod.rs`.

use super::Admin;
use crate::api::{credential, err, internal, over_tls, resolve_caller, ResolvedCaller, Transport};
use crate::kernel::Kernel;
use crate::password_check::{self, Attempt, Checked};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock, Mutex};

/// How long a confirmed password (and code) lets an admin make changes
/// without being asked again: 5 minutes, as the spec says.
pub const ADMIN_STEP_UP_SECONDS: i64 = 300;
const MAX_STEPPED_UP_SESSIONS: usize = 1024;

/// Where the kill switches live. Pressing one (`<here>/.../press`) needs no
/// step-up; everything else under it does.
pub const KILL_SWITCH_PATH: &str = "/v1/admin/kill-switch";

/// The error a change answers with when its session has not stepped up.
pub const STEP_UP_ERROR: &str = "step_up";

/// When each session last confirmed its password, by the SHA-256 of its
/// credential (the token itself is never kept). Process-wide, because the
/// plain and TLS listeners each build their own router and a session may
/// reach either; a restart forgets it, which only asks again.
static STEPPED_UP: LazyLock<Mutex<HashMap<[u8; 32], DateTime<Utc>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn key(credential: &str) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(credential.as_bytes()).into()
}

fn window() -> chrono::Duration {
    chrono::Duration::seconds(ADMIN_STEP_UP_SECONDS)
}

/// Whether a step-up made `at` still holds `now`.
pub fn fresh(at: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    at <= now && now - at < window()
}

fn mark_in(m: &mut HashMap<[u8; 32], DateTime<Utc>>, credential: &str, at: DateTime<Utc>) {
    m.retain(|_, t| at - *t < window());
    let k = key(credential);
    if !m.contains_key(&k) && m.len() >= MAX_STEPPED_UP_SESSIONS {
        if let Some(oldest) = m.iter().min_by_key(|(_, t)| *t).map(|(&id, _)| id) {
            m.remove(&oldest);
        }
    }
    m.insert(k, at);
}

/// Record that the session holding `credential` confirmed its password `at`,
/// and forget every step-up that had lapsed by then. One stamped after `at`
/// stays: another admin may have confirmed in between.
pub(crate) fn mark(credential: &str, at: DateTime<Utc>) {
    let mut m = STEPPED_UP.lock().unwrap_or_else(|e| e.into_inner());
    mark_in(&mut m, credential, at);
}

/// Until when the session holding `credential` may make changes without
/// confirming again, when its step-up still holds.
pub fn stepped_up_until(credential: &str) -> Option<DateTime<Utc>> {
    let at = *STEPPED_UP.lock().unwrap_or_else(|e| e.into_inner()).get(&key(credential))?;
    fresh(at, Utc::now()).then(|| at + window())
}

/// Whether a request needs a fresh step-up: any change, except pressing a
/// kill switch and the step-up itself.
pub fn needs_step_up(method: &Method, path: &str) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return false;
    }
    let Ok(decoded_full) = percent_encoding::percent_decode_str(path).decode_utf8() else {
        return true;
    };
    let segs: Vec<&str> = decoded_full.trim_end_matches('/').split('/').collect();
    if segs.iter().any(|s| *s == "." || *s == "..") {
        return true;
    }
    let is_step_up = segs.as_slice() == ["", "v1", "admin", "step-up"];
    let is_press = matches!(segs.as_slice(), ["", "v1", "admin", "kill-switch", "press"])
        || matches!(segs.as_slice(), ["", "v1", "admin", "kill-switch", level, id, "press"] if !level.is_empty() && !id.is_empty());
    !(is_step_up || is_press)
}

/// The guard on every admin route: signed in, an admin, and stepped up for a
/// change. It hands the handler an [`Admin`].
pub(crate) async fn guard(State(k): State<Arc<Kernel>>, mut req: Request, next: Next) -> Response {
    let p = if let Some(cached) = req.extensions().get::<ResolvedCaller>().cloned() {
        cached.person
    } else {
        match resolve_caller(&k, req.headers()).await {
            Ok(resolved) => {
                let person = resolved.person.clone();
                req.extensions_mut().insert(resolved);
                person
            }
            Err(r) => return *r,
        }
    };
    if !k.authority(&p).await.administers() {
        return err(StatusCode::FORBIDDEN, "this needs an owner or admin");
    }
    if needs_step_up(req.method(), req.uri().path()) && credential(req.headers()).and_then(stepped_up_until).is_none() {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": STEP_UP_ERROR, "message": "Confirm your password to make this change." }))).into_response();
    }
    let source = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip().to_string());
    req.extensions_mut().insert(Admin { person: p, source });
    next.run(req).await
}

/// `POST /v1/admin/step-up {password, code?}`: confirm the admin's password,
/// and their code when they use one, as sign-in checks them (a wrong one
/// counts toward the same lockout), and let this session make changes for
/// [`ADMIN_STEP_UP_SECONDS`].
pub(crate) async fn step_up(
    State(k): State<Arc<Kernel>>,
    Extension(t): Extension<Transport>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Extension(a): Extension<Admin>,
    h: HeaderMap,
    Json(b): Json<Value>,
) -> Response {
    if let Err(r) = over_tls(&k, t, peer) {
        return *r;
    }
    let Some(cred) = credential(&h) else { return err(StatusCode::UNAUTHORIZED, "sign in") };
    let password = b["password"].as_str().unwrap_or_default();
    let code = b["code"].as_str().map(str::trim).filter(|c| !c.is_empty());
    let refuse = |e: &str, m: &str| (StatusCode::FORBIDDEN, Json(json!({ "error": e, "message": m }))).into_response();
    // Checked where sign-in checks it, the identity provider for a person it
    // keeps, else the server's own store, and counted on the same counter.
    let attempt = Attempt { person: &a.person.id, password, code, machine_code: None, via: password_check::via(peer, &h), app: true };
    match password_check::check(&k, &attempt).await {
        Ok(Checked::Yes(_)) => {
            let now = Utc::now();
            mark(cred, now);
            Json(json!({ "stepped_up_until": now + window() })).into_response()
        }
        Ok(Checked::NeedsCode) => refuse("code_needed", "Enter the code from your authenticator app."),
        Ok(Checked::Wrong(_) | Checked::MustChoose) => refuse("wrong", "The password or code is wrong."),
        Ok(Checked::Locked(until)) => password_check::locked(until, Some("locked")),
        Ok(Checked::Elsewhere(_)) => unavailable(k.identity().map(|i| i.label()).unwrap_or_default()),
        Ok(Checked::Unavailable(label)) => unavailable(label),
        Err(e) => internal(e),
    }
}

fn unavailable(label: String) -> Response {
    let m = format!("{label} could not confirm your password. Try again in a few minutes.");
    (StatusCode::BAD_GATEWAY, Json(json!({ "error": "unavailable", "message": m }))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepped_up_map_stays_bounded_and_evicts_oldest() {
        let mut m = HashMap::new();
        let base = Utc::now();
        for i in 0..MAX_STEPPED_UP_SESSIONS {
            mark_in(&mut m, &format!("cred-{i}"), base + chrono::Duration::milliseconds(i as i64));
        }
        assert_eq!(m.len(), MAX_STEPPED_UP_SESSIONS);
        assert!(m.contains_key(&key("cred-0")));

        mark_in(&mut m, "cred-new", base + chrono::Duration::milliseconds(MAX_STEPPED_UP_SESSIONS as i64));
        assert_eq!(m.len(), MAX_STEPPED_UP_SESSIONS);
        assert!(!m.contains_key(&key("cred-0")), "oldest step-up entry was not evicted");
        assert!(m.contains_key(&key("cred-new")));
    }
}
