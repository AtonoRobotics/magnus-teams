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

/// The longest an account slot's name may be: as long as one label of a
/// store's host, since a second store's slot is named from its label.
const MAX_ACCOUNT_SLOT_CHARS: usize = crate::brokered::STORE_LABEL_MAX;

/// Optional named account slot under a person or project (`work`, `personal`,
/// `eu-store`), stored in vault names as `connector_<app>__<owner>__<slot>`.
/// The primary slot is `None` (`connector_<app>__<owner>`), keeping 100%
/// backward compatibility with unslotted sign-ins.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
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
        if s.is_empty() || matches!(s.as_str(), "default" | "primary") || s.len() > MAX_ACCOUNT_SLOT_CHARS || s.contains("__") || s.contains(':') {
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

    /// A slot exactly as kept in a name: one `parse` would change is not one.
    fn exact(raw: &str) -> Option<AccountSlot> {
        AccountSlot::parse(raw).filter(|s| s.0 == raw)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whose a sign-in to an app is: a person's own, or a shared project's.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SignInOwner {
    Person(String),
    Project(String),
}

impl SignInOwner {
    /// The owner whose key this is: a person's id, or a project's key. A
    /// key never holds an account slot (`AccountRef::key` adds that).
    pub(crate) fn of_key(key: &str) -> SignInOwner {
        match key.strip_prefix(PROJECT_PREFIX) {
            Some(ws) => SignInOwner::Project(ws.to_string()),
            None => SignInOwner::Person(key.to_string()),
        }
    }

    /// The key it is kept under in the vault's names.
    pub(crate) fn key(&self) -> String {
        match self {
            SignInOwner::Person(p) => p.clone(),
            SignInOwner::Project(ws) => format!("{PROJECT_PREFIX}{ws}"),
        }
    }
}

/// One account a sign-in is kept for: whose it is, and which of theirs
/// (the primary, or a named slot). Every sign-in's vault name is made from
/// one and read back into one here, so no caller reads a name itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccountRef {
    pub owner: SignInOwner,
    pub slot: Option<AccountSlot>,
}

impl AccountRef {
    pub fn new(owner: SignInOwner, slot: Option<AccountSlot>) -> AccountRef {
        AccountRef { owner, slot }
    }

    /// The primary account of the owner whose key this is.
    pub fn primary(owner_key: &str) -> AccountRef {
        AccountRef::new(SignInOwner::of_key(owner_key), None)
    }

    /// The owner's key with the slot, as it stands in a vault name and in
    /// a sign-in waiting for its code: `mo`, `mo__work`, `workspace:w1__eu`.
    pub fn key(&self) -> String {
        match &self.slot {
            Some(s) => format!("{}__{}", self.owner.key(), s.as_str()),
            None => self.owner.key(),
        }
    }

    /// The account `key` names, exactly as `key` writes it; None when it is
    /// not one.
    pub(crate) fn of_key(key: &str) -> Option<AccountRef> {
        let (base, slot) = match key.split_once("__") {
            Some((base, raw)) => (base, Some(AccountSlot::exact(raw)?)),
            None => (key, None),
        };
        (!base.is_empty()).then(|| AccountRef::new(SignInOwner::of_key(base), slot))
    }

    /// The vault name of its sign-in to `app`.
    pub(crate) fn name(&self, app: &str) -> String {
        super::connection_name(app, &self.key())
    }

    /// The app and account a vault name is a sign-in of, exactly as `name`
    /// writes it; None for anything else (an organisation's key, the old
    /// shared sign-in, a card).
    ///
    /// An app's name holds no `__` but may end in `_`, and an account's key
    /// never starts with one (`accounts::valid_person_id`), so the `__`
    /// between them is the last two of the first run of underscores: Bob's
    /// sign-in to `notes_` is `connector_notes___bob`, not `notes` and `_bob`.
    pub(crate) fn of_name(name: &str) -> Option<(String, AccountRef)> {
        let rest = name.strip_prefix("connector_")?;
        let run = rest.find("__")?;
        let key_at = run + rest[run..].bytes().take_while(|b| *b == b'_').count();
        let app = &rest[..key_at - 2];
        if app.is_empty() || app.contains("__") {
            return None;
        }
        Some((app.to_string(), AccountRef::of_key(&rest[key_at..])?))
    }

    /// The person whose own account it is; None for a shared project's.
    pub(crate) fn person(&self) -> Option<&str> {
        match &self.owner {
            SignInOwner::Person(p) => Some(p),
            SignInOwner::Project(_) => None,
        }
    }

    /// The slot as people read it: its name, or `primary`.
    pub(crate) fn slot_name(&self) -> &str {
        self.slot.as_ref().map_or("primary", AccountSlot::as_str)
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

    /// Every sign-in kept now, to `app` (or any app) and of `owner` (or
    /// anyone's): its app and account, by app, then owner, the primary
    /// before named slots. One ending is not listed.
    pub(crate) fn sign_ins(&self, vault: &Vault, app: Option<&str>, owner: Option<&SignInOwner>) -> Result<Vec<(String, AccountRef)>> {
        let mut out: Vec<(String, AccountRef)> = vault
            .names()?
            .into_iter()
            .filter_map(|n| AccountRef::of_name(&n).map(|(a, r)| (n, a, r)))
            .filter(|(_, a, r)| app.is_none_or(|x| x == a) && owner.is_none_or(|o| *o == r.owner))
            .filter(|(n, _, _)| !self.slots().get(n).is_some_and(|s| s.ending))
            .map(|(_, a, r)| (a, r))
            .collect();
        out.sort();
        Ok(out)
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
