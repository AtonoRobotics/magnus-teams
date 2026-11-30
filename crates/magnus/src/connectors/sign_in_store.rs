//! The one store for app sign-ins: each person's or shared project's own
//! sign-in to an app, and a person's Link wallet. Every read and write of
//! one goes through here: its fresh token, a new sign-in replacing it, more
//! access asked of it, and its end.
//!
//! Each sign-in has its own turn for refreshing, so one slow token endpoint
//! holds up only the calls through that one sign-in. Each has a generation,
//! moved on by every replacement and every end: a refresh writes back only
//! onto the sign-in it read, so a Disconnect or a new sign-in made while a
//! refresh was on its way is never undone by it. While a sign-in is ending
//! (revoked at the app, not yet deleted here), no one is given it.

use crate::vault::{Secret, Vault};
use anyhow::Result;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// What a workspace's key starts with where a person's id stands for a
/// person's (`shared::sign_in::owner_key`). A person id has no `:`
/// (`accounts::valid_person_id`), so neither is ever read as the other.
const PROJECT_PREFIX: &str = "workspace:";

/// Maximum length of a secondary account slot identifier.
const MAX_ACCOUNT_SLOT_CHARS: usize = 48;

/// Optional named account slot under a person or project (`work`, `personal`,
/// `eu-store`), stored in vault names as `connector_<app>__<owner>__<slot>`.
/// The primary slot is `None` (`connector_<app>__<owner>`), keeping 100%
/// backward compatibility with unslotted sign-ins.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct AccountSlot(String);

impl AccountSlot {
    /// Validate and normalize a slot identifier (`"default"` / `"primary"` / `""` -> `None`, invalid -> `Err`).
    pub fn parse_opt(raw: Option<&str>) -> std::result::Result<Option<AccountSlot>, String> {
        let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let lower = trimmed.to_ascii_lowercase();
        if matches!(lower.as_str(), "default" | "primary") {
            return Ok(None);
        }
        Self::parse(&lower).map(Some).ok_or_else(|| format!("{trimmed:?} is not a valid account slot name (use letters, digits, '.', '-' or '_')"))
    }

    pub fn parse(raw: &str) -> Option<AccountSlot> {
        let s = raw.trim().to_ascii_lowercase();
        if s.is_empty() || s.len() > MAX_ACCOUNT_SLOT_CHARS || s.contains("__") || s.contains(':') {
            return None;
        }
        let mut chars = s.chars();
        let first = chars.next()?;
        if !first.is_ascii_alphanumeric() {
            return None;
        }
        if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
            return None;
        }
        Some(AccountSlot(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Combine a base owner key (`"mo"` or `"workspace:w1"`) with an optional `AccountSlot`.
pub(crate) fn slot_owner(owner: &str, slot: Option<&AccountSlot>) -> String {
    let (base, _) = split_slot(owner);
    match slot {
        Some(s) => format!("{base}__{}", s.as_str()),
        None => base.to_string(),
    }
}

/// Split an owner-or-slotted-owner string into `(base_owner, Option<AccountSlot>)`.
pub(crate) fn split_slot(owner_with_slot: &str) -> (&str, Option<AccountSlot>) {
    match owner_with_slot.split_once("__") {
        Some((base, raw)) => (base, AccountSlot::parse(raw)),
        None => (owner_with_slot, None),
    }
}

/// Whose a sign-in to an app is: a person's own, or a shared project's.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SignInOwner {
    Person(String),
    Project(String),
}

impl SignInOwner {
    /// The owner a sign-in is kept under: a person's id, or a project's key.
    pub(crate) fn of_key(key: &str) -> SignInOwner {
        let (base, _) = split_slot(key);
        match base.strip_prefix(PROJECT_PREFIX) {
            Some(ws) => SignInOwner::Project(ws.to_string()),
            None => SignInOwner::Person(base.to_string()),
        }
    }

    /// The key it is kept under in the vault's names.
    pub(crate) fn key(&self) -> String {
        match self {
            SignInOwner::Person(p) => p.clone(),
            SignInOwner::Project(ws) => format!("{PROJECT_PREFIX}{ws}"),
        }
    }

    /// Parse `connector_<app>__<owner>[__<slot>]` into `(app, SignInOwner, Option<AccountSlot>)`.
    pub(crate) fn parse_slot(name: &str) -> Option<(String, SignInOwner, Option<AccountSlot>)> {
        let (app, rest) = name.strip_prefix("connector_")?.split_once("__")?;
        if app.is_empty() || rest.is_empty() {
            return None;
        }
        match rest.split_once("__") {
            Some((owner_key, raw_slot)) => {
                if owner_key.is_empty() {
                    return None;
                }
                let slot = AccountSlot::parse(raw_slot)?;
                Some((app.to_string(), SignInOwner::of_key(owner_key), Some(slot)))
            }
            None => Some((app.to_string(), SignInOwner::of_key(rest), None)),
        }
    }

    /// Whose sign-in to `app` a vault name is; None when it is not one (the
    /// old shared sign-in, another app's, or anything else).
    pub(crate) fn of_name(name: &str, app: &str) -> Option<SignInOwner> {
        let (parsed_app, owner, _) = Self::parse_slot(name)?;
        (parsed_app == app).then_some(owner)
    }
}

#[derive(Default)]
struct Slot {
    generation: u64,
    ending: bool,
    refreshing: Arc<tokio::sync::Mutex<()>>,
}

/// Every sign-in's turn and generation, by its vault name.
#[derive(Default)]
pub(crate) struct SignInStore {
    slots: Mutex<HashMap<String, Slot>>,
}

/// Why a refresh's write-back was refused.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Superseded {
    /// Replaced by a new sign-in since: what the refresh made is left alone.
    Replaced,
    /// Ended, or ending: what the refresh made is to be revoked too.
    Ended,
}

impl SignInStore {
    fn slots(&self) -> MutexGuard<'_, HashMap<String, Slot>> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// This sign-in's own turn to refresh. One refresh of a sign-in at a
    /// time (a refresh token may work only once); no other sign-in waits.
    pub(crate) async fn refreshing(&self, name: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let turn = self.slots().entry(name.to_string()).or_default().refreshing.clone();
        turn.lock_owned().await
    }

    /// The sign-in as stored now, and its generation. Nothing while it is
    /// ending.
    pub(crate) fn read(&self, vault: &Vault, name: &str) -> Result<(u64, Option<Secret>)> {
        let slots = self.slots();
        match slots.get(name) {
            Some(s) if s.ending => Ok((s.generation, None)),
            s => Ok((s.map_or(0, |s| s.generation), vault.get(name)?)),
        }
    }

    pub(crate) fn get(&self, vault: &Vault, name: &str) -> Result<Option<Secret>> {
        Ok(self.read(vault, name)?.1)
    }

    /// A new sign-in in place of whatever was there.
    pub(crate) fn replace(&self, vault: &Vault, name: &str, value: &str) -> Result<()> {
        let mut slots = self.slots();
        let s = slots.entry(name.to_string()).or_default();
        s.generation += 1;
        s.ending = false;
        vault.put(name, value)
    }

    /// Write back what a refresh made of the sign-in it read at
    /// `generation`: `f` is given the sign-in as stored now and gives what
    /// to keep. Refused once the sign-in was replaced or ended since.
    pub(crate) fn write_back(&self, vault: &Vault, name: &str, generation: u64, f: impl FnOnce(&str) -> Result<String>) -> Result<Result<(), Superseded>> {
        let slots = self.slots();
        let s = slots.get(name);
        if s.is_some_and(|s| s.ending) {
            return Ok(Err(Superseded::Ended));
        }
        let Some(now) = vault.get(name)? else { return Ok(Err(Superseded::Ended)) };
        if s.map_or(0, |s| s.generation) != generation {
            return Ok(Err(Superseded::Replaced));
        }
        vault.put(name, &f(now.expose())?)?;
        Ok(Ok(()))
    }

    /// Change the sign-in in place (more access asked of it): `f` is given
    /// it as stored now. Nothing when there is none.
    pub(crate) fn amend(&self, vault: &Vault, name: &str, f: impl FnOnce(&str) -> Result<String>) -> Result<()> {
        let slots = self.slots();
        if slots.get(name).is_some_and(|s| s.ending) {
            return Ok(());
        }
        let Some(now) = vault.get(name)? else { return Ok(()) };
        vault.put(name, &f(now.expose())?)
    }

    /// Begin ending a sign-in: from now on no one is given it and no
    /// refresh writes it back. What was stored, and the generation to
    /// finish (`ended`) or give it back (`kept`) with. None: there was none.
    pub(crate) fn ending(&self, vault: &Vault, name: &str) -> Result<Option<(u64, Secret)>> {
        let mut slots = self.slots();
        let s = slots.entry(name.to_string()).or_default();
        if s.ending {
            return Ok(None);
        }
        let Some(stored) = vault.get(name)? else { return Ok(None) };
        s.generation += 1;
        s.ending = true;
        Ok(Some((s.generation, stored)))
    }

    /// Finish ending it: deleted here, unless a new sign-in took its place
    /// meanwhile.
    pub(crate) fn ended(&self, vault: &Vault, name: &str, generation: u64) -> Result<()> {
        let mut slots = self.slots();
        let s = slots.entry(name.to_string()).or_default();
        if s.generation == generation && s.ending {
            s.ending = false;
            vault.remove(name)?;
        }
        Ok(())
    }

    /// It was not ended after all (the app refused to end it): it is given
    /// out again, unless a new sign-in took its place meanwhile.
    pub(crate) fn kept(&self, name: &str, generation: u64) {
        if let Some(s) = self.slots().get_mut(name).filter(|s| s.generation == generation) {
            s.ending = false;
        }
    }

    /// End it at once, here: what was stored.
    pub(crate) fn end(&self, vault: &Vault, name: &str) -> Result<Option<Secret>> {
        match self.ending(vault, name)? {
            Some((generation, stored)) => {
                self.ended(vault, name, generation)?;
                Ok(Some(stored))
            }
            None => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "sign_in_store_tests.rs"]
mod tests;
