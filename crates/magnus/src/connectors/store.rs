//! A per-store app's sign-in (Shopify; decisions/2026-11-29-shopify-brokered.md).
//!
//! Each store is its own sign-in at the store itself: the person names
//! their store (`acme`, or `acme.myshopify.com`), and the browser goes to
//! `https://<store>/admin/oauth/authorize` with Alpha Vector's app client,
//! the connector's scopes and this server's callback as the redirect.
//! The store sends the browser back to the callback with the code and an
//! `hmac` of the whole answer made with the client's secret; the callback
//! checks it, and that the answer is from the store the sign-in went to,
//! before it hands the answer on to where the sign-in was started
//! (`client_metadata::came_back`). The person's own session then finishes
//! it there, and only a signed answer is finished. The code is exchanged at
//! the store with the client's secret, and the store is kept with the
//! tokens: it is the one host the connector's microVM reaches for this
//! person (`brokered::hosts_for`).

use super::sign_in::{scopes_asked, Client, Pending, Tokens};
use super::{client_metadata, AccountRef};
use crate::config::Connector;
use crate::kernel::Kernel;
use crate::oauth::{loopback, random};
use anyhow::{anyhow, bail, Result};
use hmac::{Hmac, Mac};
use std::time::Instant;

/// Where a store is reached: its own https address. A test names a stand-in.
pub(crate) fn origin(host: &str) -> String {
    #[cfg(test)]
    if let Some(o) = stand_in::get(host) {
        return o;
    }
    format!("https://{host}")
}

/// The token request for a store's code: the client and its secret, and
/// a token that expires and is refreshed (what Shopify asks of new apps).
pub(crate) fn token_form(code: &str, c: &Client) -> Vec<(&'static str, String)> {
    let mut form = vec![("client_id", c.client_id.clone()), ("code", code.to_string()), ("expiring", "1".to_string())];
    if let Some(s) = &c.client_secret {
        form.push(("client_secret", s.clone()));
    }
    form
}

/// Whether a store's answer, its query as it came, is signed with
/// `secret`: the hex HMAC-SHA256, in `hmac`, of every other field sorted
/// and joined as `key=value` with `&`. Each field is taken as it came and
/// as decoded, since a value may be escaped (the store's `host` is
/// base64); either is the store's, as only it holds the secret.
pub(crate) fn signed(raw_query: &str, secret: &str) -> bool {
    let fields: Vec<&str> = raw_query.split('&').filter(|f| !f.is_empty()).collect();
    let Some(given) = fields.iter().find_map(|f| f.strip_prefix("hmac=")).and_then(|h| hex::decode(h).ok()) else { return false };
    let rest = || fields.iter().filter(|f| !f.starts_with("hmac=") && !f.starts_with("signature="));
    let as_sent: Vec<String> = rest().map(|f| f.to_string()).collect();
    let decoded: Vec<String> = rest().flat_map(|f| url::form_urlencoded::parse(f.as_bytes())).map(|(k, v)| format!("{k}={v}")).collect();
    [as_sent, decoded].into_iter().any(|mut parts| {
        parts.sort();
        let Ok(mut mac) = Hmac::<sha2::Sha256>::new_from_slice(secret.as_bytes()) else { return false };
        mac.update(parts.join("&").as_bytes());
        mac.verify_slice(&given).is_ok()
    })
}

/// Longest age/skew allowed on a Shopify OAuth callback `timestamp`.
const MAX_CALLBACK_SKEW_SECS: i64 = 600;

/// What is wrong with a store's answer to a sign-in that went to `store`,
/// if anything: it must be signed, fresh, and name that store.
pub(crate) fn answer_problem(raw_query: &str, store: &str, secret: Option<&str>) -> Option<&'static str> {
    let Some(secret) = secret else { return Some("this server has no secret to check the store's answer with") };
    if !signed(raw_query, secret) {
        return Some("the store's answer is not signed by it");
    }
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(raw_query.as_bytes()).into_owned().collect();
    let field = |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    let Some(ts) = field("timestamp").and_then(|t| t.parse::<i64>().ok()) else {
        return Some("the store's answer expired; start again");
    };
    if (chrono::Utc::now().timestamp() - ts).abs() > MAX_CALLBACK_SKEW_SECS {
        return Some("the store's answer expired; start again");
    }
    if field("shop").map(|v| v.to_ascii_lowercase()).as_deref() != Some(store) {
        return Some("the answer came from another store than the one signed in to");
    }
    None
}

/// Where an app removes itself from a store (Shopify's Admin API).
const UNINSTALL_PATH: &str = "/admin/api_permissions/current.json";
/// How a Disconnect that leaves the app installed for others begins.
pub(crate) const KEPT_FOR_OTHERS: &str = "others here are still connected to";

/// End a store sign-in at the store, by removing the app from it: every
/// token to that store stops working, and Shopify sends its `shop/redact`
/// two days later (`store_privacy`). Removing it would end everyone's
/// sign-in to that store, so while others here are still connected to it,
/// the app stays, and the last one to disconnect removes it. Called once
/// this sign-in is ending, when it is no longer counted.
pub(crate) async fn uninstall(k: &Kernel, app: Option<&str>, t: &Tokens, store: &str) -> (bool, String) {
    let others = k.store_sign_ins(app, store);
    if others > 0 {
        return (false, format!("{KEPT_FOR_OTHERS} {store}, so Magnus stays installed there until the last of them disconnects"));
    }
    let url = format!("{}{UNINSTALL_PATH}", origin(store));
    match k.app_egress().send(reqwest::Method::DELETE, &url, |r| r.header("X-Shopify-Access-Token", &t.access_token)).await {
        Ok(r) if r.status().is_success() => (true, format!("Magnus was removed from {store}")),
        // The token was refused: removed there already, or the sign-in had lapsed.
        Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED => {
            (false, format!("{store} no longer takes this sign-in: if Magnus is still in the store's apps, remove it there"))
        }
        Ok(r) => (false, format!("{store} refused to remove Magnus: HTTP {}", r.status())),
        Err(e) => (false, format!("could not reach {store} to remove Magnus: {e}")),
    }
}

impl Kernel {
    /// How many active (non-lapsed) sign-ins here are to `store` now (one ending is not).
    pub(crate) fn store_sign_ins(&self, app: Option<&str>, store: &str) -> usize {
        let Ok(list) = self.connecting.store.sign_ins(&self.vault, app, None) else { return 0 };
        list.into_iter()
            .filter_map(|(a, account)| self.connecting.store.get(&self.vault, &account.name(&a)).ok().flatten())
            .filter(|raw| serde_json::from_str::<Tokens>(raw.expose()).is_ok_and(|t| !t.lapsed && t.store.as_deref() == Some(store)))
            .count()
    }

    /// The store this account's sign-in to a per-store app is for.
    pub(crate) fn connection_store(&self, app: &str, account: &AccountRef) -> Option<String> {
        let raw = self.connecting.store.get(&self.vault, &account.name(app)).ok().flatten()?;
        serde_json::from_str::<Tokens>(raw.expose()).ok()?.store
    }

    /// Start signing in to a per-store app at the store `named` (or, when
    /// none is named, the one the account connected before). When the
    /// primary account already has a different store connected and no slot
    /// was named, the new store gets a slot of its own, named from its
    /// label, so it never replaces the primary's.
    pub(crate) async fn store_sign_in(&self, c: &Connector, account: &AccountRef, redirect_uri: &str, named: Option<&str>) -> Result<(String, String)> {
        let shown = c.title.clone().unwrap_or_else(|| c.name.clone());
        let Some(domain) = &c.store_domain else { bail!("{shown} is not signed in to at a store") };
        let Some(public) = self.cfg.server.public_url.as_ref() else {
            bail!("{shown} cannot be connected on this server yet: it has no public address for its sign-in to come back to");
        };
        if loopback(redirect_uri).is_err() && !self.is_web_return(c, redirect_uri) {
            bail!("sign in to {shown} from the Magnus app on this computer, or from this server's own page");
        }
        let store = match named.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => {
                crate::brokered::store_host(domain, n).ok_or_else(|| anyhow!("{n:?} is not a {shown} store's name: it is the one in your store's address, your-store.{domain}"))?
            }
            None => self.connection_store(&c.name, account).ok_or_else(|| anyhow!("name your {shown} store to connect it: the one in its address, your-store.{domain}"))?,
        };
        let target = match &account.slot {
            Some(_) => account.clone(),
            None => match self.connection_store(&c.name, account) {
                Some(existing) if existing != store => {
                    let label = store.strip_suffix(&format!(".{domain}")).unwrap_or(&store);
                    let slot = super::AccountSlot::parse(label).ok_or_else(|| anyhow!("{store} cannot be kept beside your other {shown} store: name a slot for it"))?;
                    AccountRef::new(account.owner.clone(), Some(slot))
                }
                _ => account.clone(),
            },
        };
        let Some(provider) = c.registration.as_deref() else { bail!("{shown} has no client to sign in with") };
        let not_ready = || anyhow!("{shown} cannot be connected on this server yet: Alpha Vector has not finished setting it up here");
        let (client_id, secret) = crate::registrations::client(&self.vault, provider).map_err(|e| {
            tracing::warn!("{provider}'s client: {e:#}");
            not_ready()
        })?;
        let secret = secret.ok_or_else(not_ready)?;
        let origin = origin(&store);
        let state = random();
        let callback = client_metadata::callback(public);
        let scopes = scopes_asked(&c.scopes, &[], &self.wanted_scopes(c, &target));
        let mut u = url::Url::parse(&format!("{origin}/admin/oauth/authorize"))?;
        u.query_pairs_mut().append_pair("client_id", &client_id).append_pair("scope", &scopes.join(",")).append_pair("redirect_uri", &callback).append_pair("state", &state);
        let client = Client {
            token_endpoint: format!("{origin}/admin/oauth/access_token"),
            revocation_endpoint: None,
            client_id,
            client_secret: Some(secret),
            resource: String::new(),
            relay: None,
        };
        let pending = Pending {
            app: c.name.clone(),
            account: target.clone(),
            verifier: random(),
            redirect_uri: callback,
            client,
            issuer: origin,
            iss_required: false,
            pkce: false,
            kept: None,
            hand_on: Some(redirect_uri.to_string()),
            store: Some(store),
            also: vec![],
            signed_code: None,
            at: Instant::now(),
        };
        self.connecting.sign_ins.wait(state.clone(), pending);
        Ok((u.to_string(), state))
    }
}

#[cfg(test)]
pub(crate) mod stand_in {
    //! A test's stand-in for a store, by its host. The map is shared by
    //! every test in the process, which run at once: a host stands in for
    //! one test alone, so no test's sign-in reaches another test's store.
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    fn all() -> &'static Mutex<HashMap<String, String>> {
        static M: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
        M.get_or_init(Default::default)
    }

    /// Stand `origin` in for `host`; refused when another test has it.
    pub(crate) fn set(host: &str, origin: &str) -> Result<(), String> {
        match all().lock().unwrap().entry(host.to_string()) {
            std::collections::hash_map::Entry::Occupied(o) => Err(format!("{host} already stands in for another test, at {}: name a store of your own", o.get())),
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(origin.to_string());
                Ok(())
            }
        }
    }

    pub(super) fn get(host: &str) -> Option<String> {
        all().lock().unwrap().get(host).cloned()
    }
}

#[cfg(test)]
#[path = "store_tests.rs"]
pub(super) mod tests;
