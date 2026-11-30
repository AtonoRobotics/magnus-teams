//! Where a person stands with an app: their token, refreshed when it
//! expires, whether it works, what Magnus did through it, and its end.

use super::relay;
use super::sign_in::{dead_token, granted, Tokens};
use super::{connection_name, slot_owner, split_slot, AccountSlot, SignInOwner, Standing, Superseded, OAUTH};
use crate::config::Connector;
use crate::events::Ev;
use crate::kernel::Kernel;
use crate::vault::Secret;
use anyhow::{Context, Result};
use serde_json::{json, Value};

/// One connected account slot on an app (`GET /v1/connectors` `accounts` list).
#[derive(Clone, Debug, serde::Serialize)]
pub struct ConnectedAccount {
    pub slot: Option<String>,
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<String>,
    pub state: &'static str,
    pub connected_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl Kernel {
    /// Active `(Option<AccountSlot>, full_owner_key)` entries for `(app, owner_base)`,
    /// ordered primary (`None`) first, then named slots alphabetically.
    pub(crate) fn owner_slots(&self, app: &str, owner_base: &str) -> Vec<(Option<AccountSlot>, String)> {
        let base = split_slot(owner_base).0;
        let Ok(names) = self.vault.names() else { return Vec::new() };
        let mut out: Vec<(Option<AccountSlot>, String)> = names
            .into_iter()
            .filter_map(|n| {
                let (parsed_app, whose, slot) = SignInOwner::parse_slot(&n)?;
                if parsed_app != app || whose.key() != base {
                    return None;
                }
                self.connecting.store.get(&self.vault, &n).ok().flatten()?;
                let full = slot_owner(base, slot.as_ref());
                Some((slot, full))
            })
            .collect();
        out.sort_by(|(a, _), (b, _)| a.cmp(b));
        out
    }

    /// Resolve `person` (which may already carry `__<slot>`) to the effective vault owner key:
    /// exact when present or slotted, falling back to the first connected slot when primary is empty.
    pub(crate) fn effective_slot_owner(&self, app: &str, person: &str) -> String {
        if split_slot(person).1.is_some() {
            return person.to_string();
        }
        if self.connecting.store.get(&self.vault, &connection_name(app, person)).ok().flatten().is_some() {
            return person.to_string();
        }
        self.owner_slots(app, person).into_iter().next().map_or_else(|| person.to_string(), |(_, full)| full)
    }

    /// Human-readable label of the connected account (`sam@work.com`, `eu-store.myshopify.com`, or slot name).
    pub(crate) fn slot_account_label(&self, app: &str, person: &str) -> Option<String> {
        let eff = self.effective_slot_owner(app, person);
        let stored = self.stored_sign_in(app, &eff);
        let slot_tag = split_slot(&eff).1.map(|s| s.as_str().to_string());
        match (stored.and_then(|t| t.account.or(t.store)), slot_tag) {
            (Some(acc), Some(sl)) if !acc.eq_ignore_ascii_case(&sl) && !acc.starts_with(&format!("{sl}.")) => Some(format!("{acc} ({sl})")),
            (Some(acc), _) => Some(acc),
            (None, Some(sl)) => Some(sl),
            (None, None) => None,
        }
    }

    /// The bearer token for an app, for `person` (or a specific `person__slot`).
    pub async fn connector_secret(&self, c: &Connector, person: &str) -> Result<Option<Secret>> {
        let Some(org) = &c.credential else { return Ok(None) };
        if c.auth.as_deref() != Some(OAUTH) {
            return self.vault.get(org);
        }
        let eff = self.effective_slot_owner(&c.name, person);
        let name = &connection_name(&c.name, &eff);
        let store = &self.connecting.store;
        let _turn = store.refreshing(name).await;
        let (generation, raw) = store.read(&self.vault, name)?;
        let Some(raw) = raw else { return Ok(None) };
        let mut t: Tokens = serde_json::from_str(raw.expose()).context("stored sign-in")?;
        if t.lapsed {
            return Ok(None);
        }
        let now = chrono::Utc::now().timestamp();
        if !t.expires_at.is_some_and(|at| at - REFRESH_EARLY_SECONDS <= now) {
            return Ok(Some(Secret::new(t.access_token)));
        }
        let Some(refresh) = t.refresh_token.clone() else { return Ok(None) };
        let v = match refresh_at_app(self, c, &t, refresh).await {
            Answer::Tokens(v) if !dead_token(&v) => v,
            Answer::Unreachable => return Ok(None),
            Answer::Tokens(_) | Answer::Refused => {
                let _ = store.write_back(&self.vault, name, generation, lapse)?;
                return Ok(None);
            }
        };
        let Ok(g) = granted(&v) else { return Ok(None) };
        t.access_token = g.access;
        if let Some(r) = g.refresh {
            t.refresh_token = Some(r);
        }
        if g.account.is_some() {
            t.account = g.account;
        }
        t.lifetime = g.expires.or(t.lifetime).or(Some(DEFAULT_LIFETIME_SECONDS));
        t.expires_at = t.lifetime.map(|s| now + s);
        let made = serde_json::to_string(&t)?;
        let onto = |stored: &str| -> Result<String> {
            let mut kept: Tokens = serde_json::from_str(stored).context("stored sign-in")?;
            (kept.access_token, kept.refresh_token, kept.account, kept.lifetime, kept.expires_at) =
                (t.access_token.clone(), t.refresh_token.clone(), t.account.clone(), t.lifetime, t.expires_at);
            Ok(serde_json::to_string(&kept)?)
        };
        match store.write_back(&self.vault, name, generation, onto)? {
            Ok(()) => Ok(Some(Secret::new(t.access_token))),
            Err(Superseded::Replaced) => {
                Ok(store.get(&self.vault, name)?.and_then(|raw| serde_json::from_str::<Tokens>(raw.expose()).ok()).filter(|t| !t.lapsed).map(|t| Secret::new(t.access_token)))
            }
            Err(Superseded::Ended) => {
                let (done, detail) = revoke(self, &made).await;
                tracing::info!("{}: a refresh finished after the sign-in ended; its tokens revoked {done}: {detail}", c.name);
                Ok(None)
            }
        }
    }

    /// Where `person` stands with an app, and when they signed in and as whom.
    pub async fn standing(&self, c: &Connector, person: &str) -> (Standing, Option<i64>, Option<String>) {
        if c.credential.is_none() || c.auth.as_deref() != Some(OAUTH) {
            let connected = self.connected(c, person) && !crate::consent::awaits_connect(self, c);
            return (if connected { Standing::Connected } else { Standing::Available }, None, None);
        }
        let eff = self.effective_slot_owner(&c.name, person);
        let Ok(Some(raw)) = self.connecting.store.get(&self.vault, &connection_name(&c.name, &eff)) else { return (Standing::Available, None, None) };
        let t: Option<Tokens> = serde_json::from_str(raw.expose()).ok();
        let (at, account) = t.map(|t| (t.connected_at, t.account)).unwrap_or_default();
        let works = self.connector_secret(c, &eff).await.ok().flatten().is_some();
        (if works { Standing::Connected } else { Standing::NeedsAttention }, at, account)
    }

    /// Every connected account slot of `owner_base` on `c`, primary first.
    pub async fn connected_accounts(&self, c: &Connector, owner_base: &str) -> Vec<ConnectedAccount> {
        if c.credential.is_none() || c.auth.as_deref() != Some(OAUTH) {
            return Vec::new();
        }
        let slots = self.owner_slots(&c.name, owner_base);
        let mut out = Vec::with_capacity(slots.len());
        for (slot, full) in slots {
            let Some(t) = self.stored_sign_in(&c.name, &full) else { continue };
            let works = self.connector_secret(c, &full).await.ok().flatten().is_some();
            out.push(ConnectedAccount {
                slot: slot.map(|s| s.as_str().to_string()),
                account: t.account,
                store: t.store,
                state: if works { Standing::Connected.as_str() } else { Standing::NeedsAttention.as_str() },
                connected_at: t.connected_at.and_then(|s| chrono::DateTime::from_timestamp(s, 0)),
            });
        }
        out
    }

    /// What Magnus did through an app for a person, newest first.
    pub fn recent_uses(&self, app: &str, person: &str, n: usize) -> Vec<Value> {
        let prefix = format!("{app}__");
        let mut uses: Vec<(chrono::DateTime<chrono::Utc>, Value)> = self.read(|s| {
            s.runs
                .values()
                .filter(|r| r.person == person)
                .flat_map(|r| r.intents.values().filter(|i| i.tool.starts_with(&prefix)).map(move |i| (r, i)))
                .map(|(r, i)| {
                    let done = i.result.as_ref().map(|x| !x.is_error);
                    (i.at, json!({ "action": i.tool[prefix.len()..].replace(['_', '-'], " "), "task": r.task, "at": i.at, "worked": done }))
                })
                .collect()
        });
        uses.sort_by_key(|a| std::cmp::Reverse(a.0));
        uses.into_iter().take(n).map(|(_, v)| v).collect()
    }

    /// The app asked for access the person's sign-in does not hold.
    pub fn want_scopes(&self, app: &str, person: &str, scopes: &[String]) -> Result<()> {
        let eff = self.effective_slot_owner(app, person);
        self.connecting.store.amend(&self.vault, &connection_name(app, &eff), |now| {
            let mut t: Tokens = serde_json::from_str(now).context("stored sign-in")?;
            for s in scopes {
                if !t.wants.contains(s) {
                    t.wants.push(s.clone());
                }
            }
            Ok(serde_json::to_string(&t)?)
        })
    }

    /// The person's sign-in to an app as stored, when there is one.
    fn stored_sign_in(&self, app: &str, person: &str) -> Option<Tokens> {
        self.connecting.store.get(&self.vault, &connection_name(app, person)).ok().flatten().and_then(|raw| serde_json::from_str::<Tokens>(raw.expose()).ok())
    }

    /// The access the app asked of the person's sign-in that it does not hold.
    pub fn wanted_scopes(&self, c: &Connector, person: &str) -> Vec<String> {
        let eff = self.effective_slot_owner(&c.name, person);
        self.stored_sign_in(&c.name, &eff).map(|t| t.wants).unwrap_or_default()
    }

    /// Whether the person's sign-in to an app was refused by the app.
    pub fn lapsed(&self, c: &Connector, person: &str) -> bool {
        let eff = self.effective_slot_owner(&c.name, person);
        c.auth.as_deref() == Some(OAUTH) && self.stored_sign_in(&c.name, &eff).is_some_and(|t| t.lapsed)
    }

    /// Whether `person` (or `person__slot`) can use an app now.
    pub fn connected(&self, c: &Connector, person: &str) -> bool {
        match (&c.credential, c.auth.as_deref()) {
            (None, _) => true,
            (Some(_), Some(OAUTH)) => {
                let eff = self.effective_slot_owner(&c.name, person);
                self.connecting.store.get(&self.vault, &connection_name(&c.name, &eff)).is_ok_and(|s| s.is_some())
            }
            (Some(org), _) => self.vault.names().is_ok_and(|n| n.contains(org)),
        }
    }

    /// End one person's (or project's, or specific slot's) sign-in to an app.
    pub async fn disconnect(&self, app: &str, person: &str, actor: &str) -> Result<Option<(bool, String)>> {
        let name = connection_name(app, person);
        let store = &self.connecting.store;
        if store.get(&self.vault, &name)?.is_none() {
            return Ok(None);
        }
        let base_person = split_slot(person).0;
        self.unsubscribe_push(app, base_person).await;
        if let Some(c) = self.connector(app).filter(|c| c.store_domain.is_some()) {
            let _ = self.connector_secret(&c, person).await;
        }
        let Some((generation, s)) = store.ending(&self.vault, &name)? else { return Ok(None) };
        let (done, detail) = if self.shares_grant(app, person, s.expose()) {
            (false, format!("{KEPT_FOR_SUITE}: another connected app still uses this sign-in"))
        } else {
            revoke(self, s.expose()).await
        };
        store.ended(&self.vault, &name, generation)?;
        self.live_tools.lock().await.remove(&name);
        self.brokered.stop(Some(app), Some(person)).await;
        tracing::info!("{person} disconnected {app}: revoked {done}: {detail}");
        self.emit(actor, Ev::AppDisconnected { app: app.to_string(), person: base_person.to_string(), at_provider: done, detail: detail.clone() }).await?;
        Ok(Some((done, detail)))
    }

    /// Whether another connected app or slot of the same owner holds the same OAuth grant.
    fn shares_grant(&self, app: &str, person: &str, raw: &str) -> bool {
        let Ok(ending) = serde_json::from_str::<Tokens>(raw) else { return false };
        let Ok(names) = self.vault.names() else { return false };
        let base = split_slot(person).0;
        for vault_name in names {
            let Some((other_app, owner, slot)) = SignInOwner::parse_slot(&vault_name) else { continue };
            if owner.key() != base {
                continue;
            }
            let other_full = slot_owner(&owner.key(), slot.as_ref());
            if other_app == app && other_full == person {
                continue;
            }
            let Ok(Some(other_raw)) = self.connecting.store.get(&self.vault, &vault_name) else { continue };
            let Ok(other) = serde_json::from_str::<Tokens>(other_raw.expose()) else { continue };
            let same_refresh = ending.refresh_token.is_some() && ending.refresh_token == other.refresh_token;
            let same_access = ending.refresh_token.is_none() && !ending.access_token.is_empty() && ending.access_token == other.access_token;
            if same_refresh || same_access {
                return true;
            }
        }
        false
    }

    /// End every sign-in `owner` holds across all apps and account slots.
    pub(crate) async fn end_sign_ins_of(&self, owner: &SignInOwner, actor: &str) -> Result<usize> {
        let mut n = 0;
        for name in self.vault.names()? {
            let Some((app, whose, slot)) = SignInOwner::parse_slot(&name) else { continue };
            if &whose == owner {
                let full = slot_owner(&whose.key(), slot.as_ref());
                if self.disconnect(&app, &full, actor).await?.is_some() {
                    n += 1;
                }
            }
        }
        Ok(n)
    }
}

/// Prefix on `disconnect`'s detail when a sibling app from a suite sign-in still uses the grant.
pub(crate) const KEPT_FOR_SUITE: &str = "kept at the provider for another connected app";

/// How early a token is refreshed, so it does not expire on its way.
const REFRESH_EARLY_SECONDS: i64 = 60;
/// A refreshed token's lifetime in seconds, when the app never said one.
const DEFAULT_LIFETIME_SECONDS: i64 = 3600;

/// What the app said to a refresh.
enum Answer {
    Tokens(Value),
    /// It refused: the sign-in no longer works.
    Refused,
    /// It could not be reached: the sign-in stands until it expires.
    Unreachable,
}

/// Ask for a fresh token: through the relay, which holds the client's
/// secret, or at the app's own token endpoint.
async fn refresh_at_app(k: &Kernel, c: &Connector, t: &Tokens, refresh: String) -> Answer {
    if let Some(provider) = &t.client.relay {
        return match relay::refresh(k, provider, &refresh).await {
            Ok(relay::Refreshed::Tokens { tokens }) => Answer::Tokens(tokens.as_answer()),
            Ok(relay::Refreshed::Refused { reason }) => {
                tracing::warn!("refresh for {} through the relay refused: {reason}", c.name);
                Answer::Refused
            }
            Err(e) => {
                tracing::warn!("refresh for {} through the relay: {e:#}", c.name);
                Answer::Unreachable
            }
        };
    }
    let mut form =
        vec![("grant_type", "refresh_token".to_string()), ("refresh_token", refresh), ("client_id", t.client.client_id.clone()), ("resource", t.client.resource.clone())];
    form.retain(|(k, v)| *k != "resource" || !v.is_empty());
    if let Some(s) = &t.client.client_secret {
        form.push(("client_secret", s.clone()));
    }
    match crate::token_endpoint::post(&k.app_egress(), &t.client.token_endpoint, &form).await {
        Ok(r) if r.status().is_success() => Answer::Tokens(r.json().await.unwrap_or_default()),
        Ok(r) => {
            tracing::warn!("refresh for {}: HTTP {}", c.name, r.status());
            if r.status().is_client_error() {
                Answer::Refused
            } else {
                Answer::Unreachable
            }
        }
        Err(e) => {
            tracing::warn!("refresh for {}: {e}", c.name);
            Answer::Unreachable
        }
    }
}

/// A stored sign-in marked as refused by the app.
fn lapse(stored: &str) -> Result<String> {
    let mut t: Tokens = serde_json::from_str(stored).context("stored sign-in")?;
    t.lapsed = true;
    Ok(serde_json::to_string(&t)?)
}

/// Revoke a signed-in app's tokens at its authorization server (RFC 7009):
/// whether it was done there, and what happened.
pub async fn revoke(k: &Kernel, stored: &str) -> (bool, String) {
    let Ok(t) = serde_json::from_str::<Tokens>(stored) else { return (false, "the stored sign-in could not be read".into()) };
    if let Some(provider) = &t.client.relay {
        return relay::revoke(k, provider, &[(t.refresh_token.clone(), "refresh_token"), (Some(t.access_token.clone()), "access_token")]).await;
    }
    // A store's sign-in ends at the store: the app is removed from it.
    if let Some(store) = &t.store {
        return super::store::uninstall(k, &t, store).await;
    }
    let Some(endpoint) = t.client.revocation_endpoint.clone() else {
        return (false, "the app publishes no revocation endpoint; its tokens stay valid until they expire".into());
    };
    let mut done = vec![];
    for (token, hint) in [(t.refresh_token.clone(), "refresh_token"), (Some(t.access_token.clone()), "access_token")] {
        let Some(token) = token else { continue };
        let mut form = vec![("token", token), ("token_type_hint", hint.to_string()), ("client_id", t.client.client_id.clone())];
        if let Some(s) = &t.client.client_secret {
            form.push(("client_secret", s.clone()));
        }
        match k.app_egress().send(reqwest::Method::POST, &endpoint, |r| r.form(&form)).await {
            Ok(r) if r.status().is_success() => done.push(hint),
            Ok(r) => return (false, format!("the app refused to revoke its {hint}: HTTP {}", r.status())),
            Err(e) => return (false, format!("could not reach the app's revocation endpoint: {e}")),
        }
    }
    (true, format!("revoked by the app ({})", done.join(", ")))
}

#[cfg(test)]
#[path = "standing_tests.rs"]
mod tests;
