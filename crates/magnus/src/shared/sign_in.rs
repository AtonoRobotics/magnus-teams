//! A workspace's own sign-in to an app (spec: "An identity is one account at
//! one site, owned by a person or a workspace. A vault scope is per person
//! or workspace"; "An admin grants a team connector … to the workspace with
//! rules per role. Members use it under their role"). The shared project's
//! owner signs an app the project was granted in for it; the sign-in is kept
//! in the vault under the workspace's key, never a member's. A member's own
//! agent asked in the project's chat acts through it when the member has no
//! sign-in of their own (2026-11-28-projects-without-hoops).
use super::caller::{at, Member};
use super::signs_in_per_person;
use crate::api::{err, internal};
use crate::api_error::{refuse, ApiResult};
use crate::config::Connector;
use crate::connectors::requests::{SignIn, SignInComplete};
use crate::connectors::{AccountRef, AccountSlot, SignInOwner, OAUTH};
use crate::extract::Body;
use crate::kernel::Kernel;
use crate::state::Run;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::json;
use std::sync::Arc;

/// The key a workspace's sign-ins are kept under, where a person's id is
/// for a person's (`connectors::connection_name`, `SignInOwner`).
pub(crate) fn owner_key(workspace: &str) -> String {
    SignInOwner::Project(workspace.to_string()).key()
}

/// Whether a sign-in's owner is a workspace, not a person.
pub(crate) fn is_workspace_owner(owner: &str) -> bool {
    matches!(SignInOwner::of_key(owner), SignInOwner::Project(_))
}

/// The slots a routine's `allowed_accounts` lets it use on `app`
/// (`google:work`, `primary`, or a slot for every app); None when the
/// routine is not restricted.
fn permitted_slots(allowed: &[String], app: &str) -> Option<Vec<Option<AccountSlot>>> {
    if allowed.is_empty() {
        return None;
    }
    let mut permitted: Vec<Option<AccountSlot>> = Vec::new();
    for rule in allowed {
        let named = match rule.split_once(':') {
            Some((a, slot)) if a == app => Some(slot),
            Some(_) => None,
            None => Some(rule.as_str()),
        };
        if let Some(Ok(slot)) = named.map(|n| AccountSlot::parse_opt(Some(n))) {
            if !permitted.contains(&slot) {
                permitted.push(slot);
            }
        }
    }
    Some(permitted)
}

impl Kernel {
    /// Whose sign-in a run's call to `c` acts through: its person's, or,
    /// when they have none, that of the shared project it was asked in
    /// (`room_app_workspace`).
    pub(crate) fn app_owner(&self, run: &Run, c: &Connector) -> String {
        if signs_in_per_person(c) && !self.connected(c, &run.person) {
            return self.room_app_workspace(run, c).map_or_else(|| run.person.clone(), |w| owner_key(&w));
        }
        run.person.clone()
    }

    /// The one account a run's call to `c` acts through, and the only one:
    /// the slot the call names (`account_slot`), or else the one a routine
    /// is restricted to, or else the owner's default (`default_account`).
    /// A routine's `allowed_accounts` is checked against the account chosen,
    /// so a routine kept to one account never acts through another.
    pub(crate) fn resolve_account(&self, run: &Run, c: &Connector, input: Option<&serde_json::Value>) -> std::result::Result<AccountRef, String> {
        let owner = self.app_owner(run, c);
        if c.auth.as_deref() != Some(OAUTH) {
            return Ok(AccountRef::primary(&owner));
        }
        let named = input.and_then(|v| v.get("account_slot")).and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty());
        let named = named.map(|raw| AccountSlot::parse_opt(Some(raw))).transpose()?;
        let allowed = self.read(|s| s.authority(&run.id).and_then(|t| t.schedule.as_deref()).map(|id| s.arrangements.allowed_accounts(id).to_vec()).unwrap_or_default());
        let permitted = permitted_slots(&allowed, &c.name);
        if permitted.as_ref().is_some_and(Vec::is_empty) {
            return Err(format!("this routine is restricted to accounts [{}] and may not access {}", allowed.join(", "), c.name));
        }
        let slot = match (named, &permitted) {
            (Some(slot), _) => slot,
            (None, Some(only)) if only.len() == 1 => only[0].clone(),
            (None, _) => match self.default_account(&c.name, &owner) {
                Some(a) => a.slot,
                None => {
                    let all = self.accounts_of(&c.name, &owner);
                    if all.len() > 1 {
                        let names: Vec<&str> = all.iter().map(AccountRef::slot_name).collect();
                        return Err(format!("{} has several accounts connected ({}) and no primary: the call names one in account_slot", c.name, names.join(", ")));
                    }
                    None
                }
            },
        };
        if permitted.is_some_and(|p| !p.contains(&slot)) {
            let asked = slot.as_ref().map_or("primary", AccountSlot::as_str);
            return Err(format!("this routine is restricted to accounts [{}] and may not use account slot {asked:?} on {}", allowed.join(", "), c.name));
        }
        Ok(AccountRef::new(SignInOwner::of_key(&owner), slot))
    }

    /// The shared project whose sign-in to `c` a person's own run asked in
    /// one of its chats acts through, when the person has none of their own:
    /// one that granted `c` to their role and is signed in to it
    /// (2026-11-28-projects-without-hoops).
    fn room_app_workspace(&self, run: &Run, c: &Connector) -> Option<String> {
        if c.owner.is_some() || !self.person(&run.person).is_some_and(|p| crate::policy::may_use_app(&p, c)) {
            return None;
        }
        let ws = self.read(|s| {
            let ws = s.lineage(&run.id).iter().find_map(|t| s.shared.whisper_of(t).map(|w| w.workspace.clone()))?;
            let w = s.shared.workspace(&ws)?;
            let role = w.members.get(&run.person)?;
            (*role != super::Role::Guest && w.connectors.get(&c.name).is_some_and(|roles| roles.contains(role))).then_some(ws)
        })?;
        self.workspace_signed_in(&ws, c).then_some(ws)
    }

    /// Every org app on the server as the workspace's Apps section shows it:
    /// the roles it is granted to (none when it is not the workspace's), whether
    /// it signs in, and whether the workspace is signed in to it.
    pub(crate) fn workspace_app_list(&self, w: &super::Workspace) -> serde_json::Value {
        let apps: Vec<serde_json::Value> = self
            .connectors()
            .into_iter()
            .filter(|c| c.owner.is_none())
            .map(|c| {
                json!({
                    "name": c.name,
                    "title": c.title.clone().unwrap_or_else(|| crate::connectors::title(&c.name)),
                    "roles": w.connectors.get(&c.name).cloned().unwrap_or_default(),
                    "signs_in": signs_in_per_person(&c),
                    "signed_in": signs_in_per_person(&c) && self.workspace_signed_in(&w.id, &c),
                    "web_sign_in": self.web_sign_in(&c),
                    "web_return": self.web_return(&c),
                })
            })
            .collect();
        json!(apps)
    }

    /// Whether a workspace holds a sign-in to `c` that the app still accepts.
    pub(crate) fn workspace_signed_in(&self, workspace: &str, c: &Connector) -> bool {
        let owner = owner_key(workspace);
        self.connected(c, &owner) && !self.lapsed(c, &owner)
    }
}

pub(super) fn router() -> Router<Arc<Kernel>> {
    Router::new()
        .route("/v1/workspaces/{ws}/connectors/{name}/sign-in", post(sign_in))
        .route("/v1/workspaces/{ws}/connectors/{name}/sign-in/complete", post(sign_in_complete))
        .route("/v1/workspaces/{ws}/connectors/{name}/connection", axum::routing::delete(disconnect))
}

/// The app, when it is an org app people sign in to, the workspace was granted
/// it, and `person` may access it.
fn granted(k: &Kernel, ws: &str, name: &str, person: &crate::config::Person) -> Result<Connector, (StatusCode, &'static str)> {
    let c = k.connector(name).filter(|c| c.owner.is_none() && c.auth.as_deref() == Some(OAUTH)).ok_or((StatusCode::NOT_FOUND, "no app by that name signs in"))?;
    if !k.read(|s| s.shared.workspace(ws).is_some_and(|w| w.connectors.contains_key(name))) {
        return Err((StatusCode::NOT_FOUND, "this app is not granted to the workspace; grant it first"));
    }
    if !crate::policy::may_use_app(person, &c) {
        return Err((StatusCode::FORBIDDEN, "you do not have access to this app"));
    }
    Ok(c)
}

/// The owner starts the shared project's sign-in. They sign in with the
/// account the shared project shares, not their own: what it can reach, every member
/// with a role it is open to can have the agent use.
async fn sign_in(State(k): State<Arc<Kernel>>, admin: Member<at::Owner>, Path((ws, name)): Path<(String, String)>, Body(b): Body<SignIn>) -> ApiResult {
    let c = match granted(&k, &ws, &name, &admin.person) {
        Ok(c) => c,
        Err((status, why)) => return refuse(status, why),
    };
    if k.read(|s| s.vault.kill_switch()) {
        return refuse(StatusCode::CONFLICT, "the kill switch is engaged");
    }
    Ok(match k.connector_sign_in(&c, &owner_key(&ws), &b.redirect_uri).await {
        Ok((url, state)) => Json(json!({ "authorize_url": url, "state": state })).into_response(),
        Err(e) => err(StatusCode::BAD_GATEWAY, format!("{e:#}")),
    })
}

/// Finished only for the shared project it was started for, by its owner. No conversation opens about it: a workspace has no Magnus chat
/// of its own to open one in.
async fn sign_in_complete(State(k): State<Arc<Kernel>>, admin: Member<at::Owner>, Path((ws, name)): Path<(String, String)>, Body(b): Body<SignInComplete>) -> ApiResult {
    let (Some(state), Some(code)) = (&b.state, &b.code) else { return refuse(StatusCode::BAD_REQUEST, "state and code are required") };
    if let Err((status, why)) = granted(&k, &ws, &name, &admin.person) {
        return refuse(status, why);
    }
    Ok(match k.connector_sign_in_complete(&name, &owner_key(&ws), state, code, b.iss.as_deref()).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, format!("{e:#}")),
    })
}

/// The owner ends the shared project's sign-in. Its members' agents lose the
/// app at once; members' own sign-ins are untouched. Turned off, an app keeps
/// its sign-ins, so the workspace's can still be ended, as a person's can.
async fn disconnect(State(k): State<Arc<Kernel>>, admin: Member<at::Owner>, Path((ws, name)): Path<(String, String)>) -> ApiResult {
    if !k.all_connectors().iter().any(|(c, _)| c.name == name && c.owner.is_none()) {
        return refuse(StatusCode::NOT_FOUND, "no such app");
    }
    let owner = owner_key(&ws);
    let account = k.default_account(&name, &owner).unwrap_or_else(|| AccountRef::primary(&owner));
    Ok(match k.disconnect(&name, &account, &format!("person:{}", admin.person.id)).await {
        Ok(Some((at_provider, detail))) => Json(json!({ "at_provider": at_provider, "detail": detail })).into_response(),
        Ok(None) => err(StatusCode::NOT_FOUND, "the workspace is not signed in to this app"),
        Err(e) => internal(e),
    })
}

#[cfg(test)]
#[path = "sign_in_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "sign_in_end_tests.rs"]
mod end_tests;
