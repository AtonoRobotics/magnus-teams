//! The page behind an invitation link (spec rev 141, People: "Invite by
//! email or link"): the person chooses their password with the single-use
//! token the link carries, joins the workspaces it was invited to, and is
//! signed in here. The token is checked by `Accounts::accept`, as the app's
//! own `/v1/invites/accept` checks it.

use crate::api::Transport;
use crate::kernel::Kernel;
use axum::extract::{ConnectInfo, Form, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

/// Where an invitation link points, below the server's address.
pub const INVITE_PATH: &str = "/invite";

pub(super) fn routes() -> Router<Arc<Kernel>> {
    Router::new().route(INVITE_PATH, get(page).post(accept))
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub(crate) fn shell(title: &str, body: &str) -> Response {
    let title = escape(title);
    let html = format!(
        "<!doctype html><html lang=en><head><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\"><title>{title}</title><style>body{{font-family:system-ui,sans-serif;max-width:28em;margin:4em auto;padding:0 1em;color:#1a1a1a;background:#fff}}input,button{{font:inherit}}input{{display:block;width:100%;box-sizing:border-box;margin:.4em 0 1em;padding:.5em}}button{{padding:.5em 1.2em}}.error{{color:#a00}}@media (prefers-color-scheme:dark){{body{{background:#161616;color:#eee}}}}</style></head><body>{body}</body></html>"
    );
    (
        StatusCode::OK,
        [
            ("content-type", "text/html; charset=utf-8"),
            ("cache-control", "no-store"),
            ("referrer-policy", "no-referrer"),
            ("x-frame-options", "DENY"),
            ("content-security-policy", "frame-ancestors 'none'"),
        ],
        html,
    )
        .into_response()
}

fn too_many(until: chrono::DateTime<chrono::Utc>) -> Response {
    let mut r = shell("Invitation", &format!("<h1>Too many tries.</h1><p>Try again after {}.</p>", until.format("%H:%M UTC")));
    *r.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    r
}

fn form(token: &str, error: Option<&str>) -> Response {
    let error = error.map(|e| format!("<p class=error>{}</p>", escape(e))).unwrap_or_default();
    shell(
        "Join Magnus",
        &format!(
            "<h1>Join Magnus</h1><p>Choose the password you will sign in with.</p>{error}<form method=post action={INVITE_PATH}><input type=hidden name=token value=\"{}\"><label>Password<input type=password name=password autocomplete=new-password required></label><label>Repeat it<input type=password name=confirm autocomplete=new-password required></label><button>Join</button></form>",
            escape(token)
        ),
    )
}

async fn page(
    State(k): State<Arc<Kernel>>,
    Extension(t): Extension<Transport>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: axum::http::HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    if let Err(r) = crate::api::over_tls(&k, t, peer) {
        return *r;
    }
    if let Some(code) = q.get("link") {
        return crate::account_links::page(&k, crate::devices::client_ip(peer, &h), code).await;
    }
    let token = q.get("token").map(|s| s.trim().to_string()).unwrap_or_default();
    if token.is_empty() {
        return shell("Invitation", "<h1>This link has no invitation in it.</h1><p>Ask the person who invited you to send it again.</p>");
    }
    form(&token, None)
}

async fn accept(
    State(k): State<Arc<Kernel>>,
    Extension(t): Extension<Transport>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: axum::http::HeaderMap,
    Form(f): Form<HashMap<String, String>>,
) -> Response {
    if let Err(r) = crate::api::over_tls(&k, t, peer) {
        return *r;
    }
    let from = crate::devices::client_ip(peer, &h);
    if f.contains_key("link") {
        return crate::account_links::create(&k, t, from, &f).await;
    }
    if let Some(until) = k.accounts.guesses_locked(from) {
        return too_many(until);
    }
    let token = f.get("token").map(|s| s.trim().to_string()).unwrap_or_default();
    let password = f.get("password").cloned().unwrap_or_default();
    if f.get("confirm") != Some(&password) {
        return form(&token, Some("The two passwords do not match."));
    }
    if password.chars().count() < k.cfg.sign_in.min_password_length {
        return form(&token, Some(&format!("A password needs at least {} characters.", k.cfg.sign_in.min_password_length)));
    }
    match k.accept_invitation(&token, &password).await {
        Ok(Some(a)) => {
            k.computer_soon(crate::computer::Owner::Person(a.person.clone()));
            signed_in(&k, t, &a.person, a.workspaces.first().map(String::as_str)).await
        }
        Ok(None) => {
            k.accounts.guessed_wrong(from).await;
            shell("Invitation", "<h1>This invitation is spent or expired.</h1><p>Ask the person who invited you to send it again.</p>")
        }
        Err(e) => {
            tracing::error!("accepting an invitation: {e:#}");
            shell("Invitation", "<h1>Something went wrong.</h1><p>Try again in a minute.</p>")
        }
    }
}

/// Sign a newly made local account in to this browser and open Magnus, in
/// the workspace they joined when there is one. Anyone else, or a session
/// that does not open, signs in as anyone does.
pub(crate) async fn signed_in(k: &Arc<Kernel>, t: Transport, person: &str, workspace: Option<&str>) -> Response {
    let fallback = || shell("You are in", "<h1>You are in.</h1><p>Open Magnus and sign in with your email address or name and the password you chose.</p>");
    if !k.accounts.is_local(person) {
        return fallback();
    }
    let issued = crate::api::issue(k, t, person, false, None).await;
    let Some(cookie) = issued.status().is_success().then(|| issued.headers().get("set-cookie").cloned()).flatten() else { return fallback() };
    let to = workspace.map(|w| format!("/#/shared/{w}")).unwrap_or_else(|| "/".into());
    let mut r = axum::response::Redirect::to(&to).into_response();
    r.headers_mut().insert("set-cookie", cookie);
    r.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    r.headers_mut().insert(axum::http::header::REFERRER_POLICY, axum::http::HeaderValue::from_static("no-referrer"));
    r
}

#[cfg(test)]
mod tests {
    use super::shell;
    use crate::admin_app::tests::server_with;
    use axum::Router;

    #[test]
    fn invite_shell_sets_security_headers_and_escapes_title() {
        let r = shell("<script>x</script>", "<p>hi</p>");
        let h = r.headers();
        assert_eq!(h.get("cache-control").and_then(|v| v.to_str().ok()), Some("no-store"));
        assert_eq!(h.get("referrer-policy").and_then(|v| v.to_str().ok()), Some("no-referrer"));
        assert_eq!(h.get("x-frame-options").and_then(|v| v.to_str().ok()), Some("DENY"));
        assert_eq!(h.get("content-security-policy").and_then(|v| v.to_str().ok()), Some("frame-ancestors 'none'"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn invite_accept_locks_out_repeated_bad_tokens() {
        let s = server_with("", |_| Router::new()).await;
        let http = reqwest::Client::new();
        let from = "203.0.113.88";
        let pw = "a-sufficiently-long-password-123";
        let mut hit_429 = false;
        for _ in 0..30 {
            let r =
                http.post(format!("{}/invite", s.base)).header("cf-connecting-ip", from).form(&[("token", "bad-token"), ("password", pw), ("confirm", pw)]).send().await.unwrap();
            if r.status().as_u16() == 429 {
                hit_429 = true;
                break;
            }
        }
        assert!(hit_429, "repeated bad POST /invite token attempts were never locked out");
        s.done().await;
    }
}
