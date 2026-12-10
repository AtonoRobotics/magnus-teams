//! Inviting someone to the server by link (spec rev 142, Administration,
//! People: "Invite by email or link"). An admin makes a link that carries a
//! role; whoever opens it on the `/invite` page gives their name, email
//! address and password, and their account is made with that role. A link
//! works once and for `crate::accounts::INVITE_DAYS` days. The log keeps
//! only its code's hash, as the accounts store keeps a token's.
//!
//! Attempts are counted like wrong passwords at sign-in
//! (`Accounts::guessed_wrong`, per address), so codes cannot be guessed at speed.

use crate::admin_app::invite_page::{escape, shell, signed_in, INVITE_PATH};
use crate::api::Transport;
use crate::events::Ev;
use crate::kernel::Kernel;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{DateTime, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// One change to the server's invite links.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Change {
    /// A link made by `by`, giving `role` (owner, admin, member or guest).
    Made { hash: String, role: String, by: String, expires: DateTime<Utc> },
    /// A link spent: its account was made.
    Used { hash: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub role: String,
    pub by: String,
    pub expires: DateTime<Utc>,
}

/// The links not yet spent, by their code's hash.
#[derive(Default, Clone, Debug)]
pub struct Ledger {
    links: BTreeMap<String, Link>,
}

/// Nothing for spent audit history, except unspent links made by the erased
/// person are dropped so they can never be redeemed afterwards.
impl crate::forget::Forget for Ledger {
    fn forget(&mut self, who: &crate::forget::Erased) {
        self.links.retain(|_, l| !who.is(&l.by));
    }
}

impl Ledger {
    pub fn apply(&mut self, c: &Change) {
        match c {
            Change::Made { hash, role, by, expires } => {
                self.links.insert(hash.clone(), Link { role: role.clone(), by: by.clone(), expires: *expires });
            }
            Change::Used { hash } => {
                self.links.remove(hash);
            }
        }
    }

    /// The link a code opens, while it is unspent and unexpired.
    pub fn live(&self, code: &str, now: DateTime<Utc>) -> Option<&Link> {
        self.links.get(&hash(code)).filter(|l| l.expires > now)
    }
}

fn hash(code: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(code.trim().as_bytes()))
}

/// The link's path below the server's address.
pub fn link_path(code: &str) -> String {
    format!("{INVITE_PATH}?link={code}")
}

/// Accepting is one at a time, so a link is spent exactly once.
static SPENDING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn issuer_still_allowed(k: &Kernel, link: &Link) -> bool {
    if !crate::admin_app::roles::ROLES.contains(&link.role.as_str()) {
        return false;
    }
    if matches!(link.by.as_str(), "console" | "kernel") {
        return true;
    }
    if k.person(&link.by).is_none() {
        return false;
    }
    if !k.accounts.try_status(&link.by).await.is_ok_and(|s| s == crate::accounts::Status::Active) {
        return false;
    }
    k.may_give_role(&format!("person:{}", link.by), "", &link.role).await.is_ok()
}

/// Make a link for `role`, as the admin answers it: the link when the server
/// has a public address, and plainly that it has none when it does not.
pub async fn made(k: &Kernel, actor: &str, role: &str) -> Response {
    let mut raw = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    let code = hex::encode(raw);
    let expires = Utc::now() + chrono::Duration::days(crate::accounts::INVITE_DAYS);
    let by = actor.split_once(':').map_or(actor, |(_, id)| id).to_string();
    if let Err(e) = k.emit(actor, Ev::AccountLink(Change::Made { hash: hash(&code), role: role.into(), by, expires })).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": format!("{e:#}") }))).into_response();
    }
    let link = crate::passwords::link_base(&k.cfg).map(|base| format!("{base}{}", link_path(&code)));
    let body = json!({ "by_link": true, "role": role, "link": link, "link_base": link.is_some(), "path": link_path(&code), "emailed": false, "expires": expires });
    (StatusCode::CREATED, Json(body)).into_response()
}

fn form(code: &str, error: Option<&str>) -> Response {
    let error = error.map(|e| format!("<p class=error>{}</p>", escape(e))).unwrap_or_default();
    shell(
        "Join Magnus",
        &format!(
            "<h1>Join Magnus</h1><p>Make your account. You sign in with your email address and the password you choose.</p>{error}<form method=post action={INVITE_PATH}><input type=hidden name=link value=\"{}\">{}<button>Join</button></form>",
            escape(code),
            crate::invitations::signup_fields()
        ),
    )
}

fn ended() -> Response {
    shell("Invitation", "<h1>This invitation is spent or expired.</h1><p>Ask the person who invited you to send it again.</p>")
}

fn too_many(until: DateTime<Utc>) -> Response {
    let mut r = shell("Invitation", &format!("<h1>Too many tries.</h1><p>Try again after {}.</p>", until.format("%H:%M UTC")));
    *r.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    r
}

fn live(k: &Kernel, code: &str) -> Option<Link> {
    k.read(|s| s.account_links.live(code, Utc::now()).cloned())
}

/// The form behind a link, or why there is none.
pub async fn page(k: &Kernel, from: std::net::IpAddr, code: &str) -> Response {
    if let Some(until) = k.accounts.guesses_locked(from) {
        return too_many(until);
    }
    let Some(link) = live(k, code) else {
        k.accounts.guessed_wrong(from).await;
        return ended();
    };
    if !issuer_still_allowed(k, &link).await {
        k.accounts.guessed_wrong(from).await;
        return ended();
    }
    form(code, None)
}

/// Make the account a link gives, sign them in, and spend the link.
pub async fn create(k: &Arc<Kernel>, t: Transport, from: std::net::IpAddr, f: &HashMap<String, String>) -> Response {
    if let Some(until) = k.accounts.guesses_locked(from) {
        return too_many(until);
    }
    let code = f.get("link").map(|s| s.trim().to_string()).unwrap_or_default();
    let spending = SPENDING.lock().await;
    let _ = k.accounts.refresh_people().await;
    let Some(link) = live(k, &code) else {
        drop(spending);
        k.accounts.guessed_wrong(from).await;
        return ended();
    };
    if !issuer_still_allowed(k, &link).await {
        drop(spending);
        k.accounts.guessed_wrong(from).await;
        return ended();
    }
    let who = match crate::invitations::signup(k, f) {
        Ok(who) => who,
        Err(why) => {
            drop(spending);
            return form(&code, Some(&why.answer(k).await));
        }
    };
    let wrong = || form(&code, Some("Something went wrong. Try again in a minute."));
    let Some(id) = crate::invitations::free_id(k, &who.email) else { return form(&code, Some("No account name derives from that address.")) };
    let directory = if matches!(link.role.as_str(), "owner" | "admin") { crate::accounts::Role::Admin } else { crate::accounts::Role::Member };
    let token = match k.invite_account(&id, &who.name, &who.email, directory).await {
        Ok(t) => t,
        Err((_, _, m)) => {
            tracing::error!("an account from an invite link: {m}");
            return wrong();
        }
    };
    if !matches!(k.accounts.accept(&token, &who.password).await, Ok(Some(_))) {
        if let Err(e) = k.accounts.remove_person_as(&id, crate::accounts::Guard::Kernel).await {
            tracing::error!("taking back {id}'s account: {e:#}");
        }
        return wrong();
    }
    let changes = k.account_changes.lock().await;
    let still_ok = live(k, &code).is_some() && issuer_still_allowed(k, &link).await;
    if !still_ok {
        drop(changes);
        if let Err(e) = k.accounts.remove_person_as(&id, crate::accounts::Guard::Kernel).await {
            tracing::error!("taking back {id}'s account: {e:#}");
        }
        return ended();
    }
    let roles = crate::admin_app::roles::with_role(&[], &link.role);
    let actor_used = format!("person:{id}");
    let actor_role = format!("person:{}", link.by);
    let evs = vec![(actor_used.as_str(), Ev::AccountLink(Change::Used { hash: hash(&code) })), (actor_role.as_str(), Ev::RolesSet { person: id.clone(), roles })];
    if let Err(e) = k.emit_all(evs).await {
        tracing::error!("spending an invite link: {e:#}");
        drop(changes);
        if let Err(rm) = k.accounts.remove_person_as(&id, crate::accounts::Guard::Kernel).await {
            tracing::error!("taking back {id}'s account: {rm:#}");
        }
        return wrong();
    }
    drop(changes);
    drop(spending);
    signed_in(k, t, &id, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_works_once_and_until_it_expires() {
        let now = Utc::now();
        let mut l = Ledger::default();
        l.apply(&Change::Made { hash: hash("abc"), role: "member".into(), by: "sam".into(), expires: now + chrono::Duration::days(1) });
        assert!(l.live("abc", now).is_some());
        assert!(l.live("abd", now).is_none(), "another code opened it");
        assert!(l.live("abc", now + chrono::Duration::days(2)).is_none(), "an expired link opened");
        l.apply(&Change::Used { hash: hash("abc") });
        assert!(l.live("abc", now).is_none(), "a spent link opened again");
    }

    #[test]
    fn erased_issuer_links_are_forgotten() {
        let now = Utc::now();
        let mut l = Ledger::default();
        l.apply(&Change::Made { hash: hash("sam-code"), role: "member".into(), by: "sam".into(), expires: now + chrono::Duration::days(1) });
        l.apply(&Change::Made { hash: hash("ana-code"), role: "member".into(), by: "ana".into(), expires: now + chrono::Duration::days(1) });
        crate::forget::Forget::forget(&mut l, &crate::forget::Erased { person: "sam".into(), ..Default::default() });
        assert!(l.live("sam-code", now).is_none(), "erased issuer link remained live");
        assert!(l.live("ana-code", now).is_some(), "unrelated issuer link was dropped");
    }
}
