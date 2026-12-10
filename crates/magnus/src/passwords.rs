//! A person's own password: changing it in Settings with the current one,
//! and asking for a recovery email when it is forgotten. The recovery page
//! the email links to is `/reset` (api.rs).

use crate::api::{credential, err, internal, over_tls, who, Transport};
use crate::config::Config;
use crate::events::Ev;
use crate::extract::Caller;
use crate::kernel::Kernel;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;

type K = State<Arc<Kernel>>;

pub fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/account/password", get(rules).post(change))
        .route("/v1/account/totp", get(totp_status).delete(totp_remove))
        .route("/v1/account/totp/begin", post(totp_begin))
        .route("/v1/account/totp/confirm", post(totp_confirm))
        .route("/v1/password-reset/request", post(password_reset_request))
        .merge(crate::mail_settings::router())
}

/// Whether this person's password is kept here, and so changed here: with no
/// identity provider, everyone's; with one, only people the server itself
/// keeps (#429). The owner's backup password under a provider is set on the
/// server's own machine (`magnus password`), never over the network.
async fn kept_here(k: &Kernel, person: &str) -> bool {
    crate::password_check::provider_for(k, person).await.is_none() && (k.identity().is_none() || k.accounts.has_password(person).await)
}

/// What Settings needs to draw the form: whether the password is changed
/// here, how long a new one must be, and where it is changed otherwise.
async fn rules(State(k): K, Caller(p): Caller) -> Response {
    let here = kept_here(&k, &p.id).await;
    Json(json!({ "here": here, "min_length": k.cfg.sign_in.min_password_length, "provider": k.identity().map(|i| i.label()) })).into_response()
}

/// The signed-in person's two-factor authenticator status and explicit time-zone flag.
async fn totp_status(State(k): K, Caller(p): Caller) -> Response {
    let here = kept_here(&k, &p.id).await;
    let enrolled = k.accounts.has_totp(&p.id).await;
    let code_required = k.accounts.policy().await.map(|pol| pol.code_required).unwrap_or(false);
    let tz_explicit = k.read(|s| s.identity.preferences_of(&p.id).and_then(|v| v.get("timezone")).is_some());
    Json(json!({ "here": here, "enrolled": enrolled, "code_required": code_required, "timezone_explicit": tz_explicit })).into_response()
}

/// Start enrolling an authenticator app in Settings › Account.
async fn totp_begin(State(k): K, Extension(t): Extension<Transport>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Caller(p): Caller) -> Response {
    if let Err(r) = over_tls(&k, t, peer) {
        return *r;
    }
    if !kept_here(&k, &p.id).await {
        let at = k.identity().map(|i| i.label()).unwrap_or_else(|| "your sign-in provider".into());
        return err(StatusCode::CONFLICT, format!("Two-factor authentication is managed by {at}."));
    }
    let (secret, uri) = k.accounts.begin_totp(&p.id);
    Json(json!({ "secret": secret, "uri": uri })).into_response()
}

/// The person's current password from `b`, checked: adding, replacing or
/// removing an authenticator takes it, so a session alone cannot lock its
/// owner out.
async fn current_password(k: &Kernel, person: &str, peer: SocketAddr, h: &HeaderMap, b: &Value) -> Result<(), Box<Response>> {
    let password = b["current_password"].as_str().unwrap_or_default();
    if password.is_empty() {
        return Err(Box::new(err(StatusCode::FORBIDDEN, "Enter your current password to change two-factor authentication.")));
    }
    match k.accounts.confirm_password(person, password, crate::password_check::via(peer, h)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(crate::accounts::SignInError::Locked(until))) => Err(Box::new(crate::password_check::locked(until, None))),
        Ok(Err(_)) => Err(Box::new(err(StatusCode::FORBIDDEN, "The current password is wrong."))),
        Err(e) => Err(Box::new(internal(e))),
    }
}

/// Change how `person` signs in, the one way (decision
/// `2026-11-23-credential-changes-end-other-sessions.md`): the current
/// password from `b` first, then `change`, then every other session of
/// theirs ends on the record; the one making the change stays. The
/// password's own change does the same in one transaction
/// (`Accounts::change_password`).
async fn credential_change<F>(k: &Kernel, person: &str, peer: SocketAddr, h: &HeaderMap, b: &Value, change: F) -> Response
where
    F: std::future::Future<Output = Result<Value, Response>>,
{
    if let Err(r) = current_password(k, person, peer, h, b).await {
        return *r;
    }
    let mut v = match change.await {
        Ok(v) => v,
        Err(r) => return r,
    };
    let ended = match k.accounts.end_others(person, credential(h).unwrap_or_default()).await {
        Ok(ended) => ended,
        Err(e) => return internal(e),
    };
    let actor = format!("person:{person}");
    let evs: Vec<(&str, Ev)> = ended.iter().map(|session| (actor.as_str(), Ev::SignedOut { person: person.to_string(), session: session.clone() })).collect();
    if !evs.is_empty() {
        if let Err(e) = k.emit_all(evs).await {
            return internal(e);
        }
    }
    v["signed_out"] = json!(ended.len());
    Json(v).into_response()
}

/// Confirm the authenticator app with a 6-digit code from it, and the
/// current password: the first one too.
async fn totp_confirm(
    State(k): K,
    Extension(t): Extension<Transport>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Caller(p): Caller,
    h: HeaderMap,
    Json(b): Json<Value>,
) -> Response {
    if let Err(r) = over_tls(&k, t, peer) {
        return *r;
    }
    if !kept_here(&k, &p.id).await {
        let at = k.identity().map(|i| i.label()).unwrap_or_else(|| "your sign-in provider".into());
        return err(StatusCode::CONFLICT, format!("Two-factor authentication is managed by {at}."));
    }
    let code = b["code"].as_str().unwrap_or_default().trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return err(StatusCode::BAD_REQUEST, "Enter the 6-digit code from your authenticator app.");
    }
    let change = async {
        match k.accounts.confirm_totp(&p.id, code).await {
            Ok(true) => Ok(json!({ "ok": true, "enrolled": true })),
            Ok(false) => Err(err(StatusCode::BAD_REQUEST, "That 6-digit code did not match. Check the time on your device and try again.")),
            Err(e) => Err(internal(e)),
        }
    };
    credential_change(&k, &p.id, peer, &h, &b, change).await
}

/// Remove the signed-in person's authenticator app when the server policy does not require one.
async fn totp_remove(
    State(k): K,
    Extension(t): Extension<Transport>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Caller(p): Caller,
    h: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if let Err(r) = over_tls(&k, t, peer) {
        return *r;
    }
    if !kept_here(&k, &p.id).await {
        let at = k.identity().map(|i| i.label()).unwrap_or_else(|| "your sign-in provider".into());
        return err(StatusCode::CONFLICT, format!("Two-factor authentication is managed by {at}."));
    }
    if k.accounts.policy().await.map(|pol| pol.code_required).unwrap_or(false) {
        return err(StatusCode::CONFLICT, "This server requires an authenticator code for everyone. Enrolling a new app replaces the current one.");
    }
    let b: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let change = async {
        match k.accounts.remove_totp(&p.id).await {
            Ok(_) => Ok(json!({ "ok": true, "enrolled": false })),
            Err(e) => Err(internal(e)),
        }
    };
    credential_change(&k, &p.id, peer, &h, &b, change).await
}

/// Change the signed-in person's password with their current one. A wrong
/// current password counts as a wrong password at sign-in from the same
/// place does; the new one ends every other session of theirs.
async fn change(State(k): K, Extension(t): Extension<Transport>, ConnectInfo(peer): ConnectInfo<SocketAddr>, h: HeaderMap, Json(b): Json<Value>) -> Response {
    if let Err(r) = over_tls(&k, t, peer) {
        return *r;
    }
    let p = match who(&k, &h).await {
        Ok(p) => p,
        Err(r) => return *r,
    };
    if !kept_here(&k, &p.id).await {
        let at = k.identity().map(|i| i.label()).unwrap_or_else(|| "your sign-in provider".into());
        return err(StatusCode::CONFLICT, format!("Your password is kept by {at}. Change it there."));
    }
    let current = b["current_password"].as_str().unwrap_or_default();
    let new = b["new_password"].as_str().unwrap_or_default();
    let least = k.cfg.sign_in.min_password_length;
    if new.chars().count() < least {
        return err(StatusCode::BAD_REQUEST, format!("The new password needs at least {least} characters."));
    }
    if new == current {
        return err(StatusCode::BAD_REQUEST, "The new password is the same as the current one.");
    }
    let keep = credential(&h).unwrap_or_default();
    match k.accounts.change_password(&p.id, current, new, crate::password_check::via(peer, &h), keep).await {
        Ok(Ok(ended)) => {
            let actor = format!("person:{}", p.id);
            let mut evs = vec![(actor.as_str(), Ev::PasswordChanged { person: p.id.clone(), how: "settings".into() })];
            evs.extend(ended.iter().map(|session| (actor.as_str(), Ev::SignedOut { person: p.id.clone(), session: session.clone() })));
            if let Err(e) = k.emit_all(evs).await {
                return internal(e);
            }
            Json(json!({ "ok": true, "signed_out": ended.len() })).into_response()
        }
        // Not 401: that would read as the session ending.
        Ok(Err(crate::accounts::SignInError::Locked(until))) => crate::password_check::locked(until, None),
        Ok(Err(_)) => err(StatusCode::FORBIDDEN, "The current password is wrong."),
        Err(e) => internal(e),
    }
}

/// Where account links point: the configured mail base, else the server's
/// public address, else the public hostname when pairing is on. Nothing else
/// is trusted: the request's own host is attacker-controlled, so without
/// one of these no recovery mail goes out at all (#541).
pub(crate) fn link_base(cfg: &Config) -> Option<String> {
    if let Some(base) = cfg.mail.as_ref().and_then(|m| m.link_base.clone()) {
        return Some(base.trim_end_matches('/').to_string());
    }
    if let Some(u) = &cfg.server.public_url {
        return Some(u.as_str().to_string());
    }
    cfg.client_certs.as_ref().map(|c| format!("https://{}", c.hostname))
}

/// The recovery email for `person`'s token: its subject and text, linking
/// to `base`, and naming the username the new password goes with.
fn recovery_mail(base: &str, person: &str, token: &str) -> (&'static str, String) {
    let link = format!("{base}/reset?token={token}");
    let text = format!("Someone asked to recover the Magnus password for this address. Choose a new one in the next hour:\n\n{link}\n\nThen sign in with this email address or your username, {person}.\n\nIf that was not you, ignore this email: the password stays as it is. Choosing a new password signs every device out, and any authenticator codes stop working until new ones are enrolled.");
    ("Recover your Magnus password", text)
}

/// The email for an account an admin added that has no password yet: its
/// subject and text, linking to the invitation page, where they choose
/// their first password (and no sign-up form).
fn first_password_mail(base: &str, person: &str, token: &str) -> (&'static str, String) {
    let link = format!("{base}{}", crate::invitations::invite_path(token));
    let text = format!("Your Magnus account is ready and waiting for its password. Choose it within {} days:\n\n{link}\n\nThen sign in with this email address or your username, {person}.\n\nIf you did not ask for this, ignore this email.", crate::accounts::INVITE_DAYS);
    ("Choose your Magnus password", text)
}

/// A link minted for the holder of an address.
enum Minted {
    /// An active account's one-hour recovery token.
    Recovery { person: String, token: String },
    /// A fresh invitation for an account still waiting for its first password.
    First { person: String, token: String },
}

/// The link the holder of `email` needs to choose a password, minted:
/// recovery for an active account, a fresh invitation for one an admin
/// added that has none yet. Nothing for anyone else, or for a repeat
/// within `RESET_RESEND_SECONDS`.
async fn mint(k: &Kernel, email: &str) -> anyhow::Result<Option<Minted>> {
    if let Some(r) = k.accounts.request_reset(email).await? {
        return Ok(r.send.then_some(Minted::Recovery { person: r.person, token: r.token }));
    }
    let Some(person) = crate::invitations::holder(k, email) else { return Ok(None) };
    if k.accounts.try_status(&person).await? != crate::accounts::Status::Invited {
        return Ok(None);
    }
    Ok(k.accounts.invite_again(&person, email).await?.map(|token| Minted::First { person, token }))
}

/// Email whoever holds `email` a link to choose their password: "Forgot
/// password?" asks this, and so does a sign-up form given an address that
/// already has an account. Never waits for the mail server: delivery runs
/// behind, so held addresses answer no slower than unknown ones (#541).
pub async fn email_password_link(k: &Arc<Kernel>, email: &str) -> anyhow::Result<()> {
    let email = email.trim().to_lowercase();
    let Some(minted) = mint(k, &email).await? else { return Ok(()) };
    let (Minted::Recovery { person, .. } | Minted::First { person, .. }) = &minted;
    let person = person.clone();
    let Some(base) = link_base(&k.cfg) else {
        tracing::warn!("password link for {person}: no trusted link base, nothing sent; set [server] public_url");
        return Ok(());
    };
    let (subject, text) = match &minted {
        Minted::Recovery { token, .. } => recovery_mail(&base, &person, token),
        Minted::First { token, .. } => first_password_mail(&base, &person, token),
    };
    let delivery = k.clone();
    tokio::spawn(async move {
        match crate::mailer::send(&delivery, &email, subject, text).await {
            Ok(true) => {}
            Ok(false) => tracing::warn!("password link for {person}: no [mail] is set, nothing sent"),
            Err(e) => tracing::error!("password link email to {email} failed: {e:#}"),
        }
    });
    Ok(())
}

/// Ask for a password email: whoever holds the address gets a link to
/// choose one (`email_password_link`). The answer never says whether
/// anyone did (#533).
async fn password_reset_request(State(k): K, Extension(t): Extension<Transport>, ConnectInfo(peer): ConnectInfo<SocketAddr>, Json(b): Json<Value>) -> Response {
    if let Err(r) = over_tls(&k, t, peer) {
        return *r;
    }
    match email_password_link(&k, b["email"].as_str().unwrap_or_default()).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => internal(e),
    }
}

#[cfg(test)]
mod tests {
    use super::{first_password_mail, link_base, recovery_mail};
    use crate::legal::TEST_CONFIG as LEGAL;

    /// A config with `server` lines added to `[server]` and `rest`
    /// after it.
    fn load(server: &str, rest: &str) -> anyhow::Result<crate::config::Config> {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("magnus.toml");
        let text = format!("[server]\nstate_dir = \"/s\"\nlisten = \"127.0.0.1:0\"\n{server}\n[database]\nurl = \"postgres://x\"\n[model]\nname = \"m\"\nadapter = \"a\"\nmax_tokens = 1\n{LEGAL}{rest}");
        std::fs::write(&p, text).unwrap();
        crate::config::Config::load(&p)
    }

    const MAIL: &str = "[mail]\nhost = \"127.0.0.1\"\nfrom = \"magnus@example.com\"\n";

    /// The recovery link goes to the server's public address when no mail
    /// base is set, a mail base still wins, and with neither (nor pairing)
    /// there is no link at all: the request's host is never used.
    #[test]
    fn the_recovery_link_uses_the_public_address() {
        let public = load("public_url = \"https://teams.pyrallon.ai/\"", MAIL).unwrap();
        assert_eq!(link_base(&public).as_deref(), Some("https://teams.pyrallon.ai"));
        let (_, text) = recovery_mail(&link_base(&public).unwrap(), "dave", "abc123");
        assert!(text.contains("\nhttps://teams.pyrallon.ai/reset?token=abc123\n"), "{text}");
        assert!(text.contains("your username, dave."), "the mail does not name the username: {text}");
        let both = load("public_url = \"https://teams.pyrallon.ai\"", &format!("{MAIL}link_base = \"https://recovery.example/\"\n")).unwrap();
        assert_eq!(link_base(&both).as_deref(), Some("https://recovery.example"));
        assert_eq!(link_base(&load("", MAIL).unwrap()), None);
    }

    /// An added account with no password gets the invitation page, where
    /// they only choose a password: never a sign-up form.
    #[test]
    fn a_first_password_link_is_the_invitation_page() {
        let (_, text) = first_password_mail("https://teams.pyrallon.ai", "dave", "abc123");
        assert!(text.contains("\nhttps://teams.pyrallon.ai/invite?token=abc123\n"), "{text}");
        assert!(!text.contains("link="), "a sign-up link went to an added account: {text}");
        assert!(text.contains("your username, dave."), "{text}");
    }

    /// A public address that is not https, or carries a path, stops the
    /// server at startup instead of mailing a wrong link later.
    #[test]
    fn a_wrong_public_address_is_refused_at_load() {
        for bad in ["http://teams.pyrallon.ai", "teams.pyrallon.ai"] {
            let e = load(&format!("public_url = \"{bad}\""), "").unwrap_err();
            assert!(format!("{e:#}").contains("public_url"), "{bad}: {e:#}");
        }
    }
}

#[cfg(test)]
#[path = "credential_change_tests.rs"]
mod credential_change_tests;
