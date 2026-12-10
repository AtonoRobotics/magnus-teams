//! A person's role on the server (spec rev 141, People; spec, Roles): owner,
//! admin, member or guest. A guest reads and chats only. The role is kept as
//! the person's roles always were, by `RolesSet`, beside any other role they
//! hold (developer, say); an owner or admin is also an admin in the server's
//! own directory, so every check that reads either agrees.

use crate::accounts::Role as Directory;
use crate::events::Ev;
use crate::kernel::Kernel;
use axum::http::StatusCode;

/// The four roles, most trusted first.
pub const ROLES: [&str; 4] = ["owner", "admin", "member", "guest"];

/// What a guest's refused boundary action names as its rule.
pub const GUEST_RULE: &str = "kernel:guest_reads_and_chats_only";

pub type Refusal = crate::people::Refusal;

/// `roles` with its one role of the four replaced by `role`, the rest kept.
pub fn with_role(roles: &[String], role: &str) -> Vec<String> {
    let mut out: Vec<String> = roles.iter().filter(|r| !ROLES.contains(&r.as_str())).cloned().collect();
    out.push(role.to_string());
    out
}

impl Kernel {
    /// The owners who are turned on, by id.
    pub async fn active_owners(&self) -> Vec<String> {
        let mut out = vec![];
        for p in self.people().owners() {
            if self.accounts.status(&p.id).await != crate::accounts::Status::Disabled {
                out.push(p.id);
            }
        }
        out
    }

    /// Give `id` one of the four roles, as `actor`, if the account rule
    /// lets them (`may_give_role`). Checked and made under the account
    /// lock, so two owners demoting each other at once leave one.
    pub async fn set_server_role(&self, actor: &str, id: &str, role: &str) -> Result<(), Refusal> {
        if !ROLES.contains(&role) {
            return Err((StatusCode::BAD_REQUEST, "invalid", "The role is owner, admin, member or guest.".into()));
        }
        let _one = self.account_changes.lock().await;
        self.may_give_role(actor, id, role).await?;
        self.put_server_role(actor, id, role).await
    }

    /// Give an account made a moment ago, by the same invitation or link
    /// that was allowed when it was made, the role it was made with.
    /// Nothing else calls this: every other role change passes the account
    /// rule (`set_server_role`).
    pub(crate) async fn new_account_role(&self, actor: &str, id: &str, role: &str) -> Result<(), Refusal> {
        let _one = self.account_changes.lock().await;
        self.put_server_role(actor, id, role).await
    }

    /// Give `id` the role `role`, the caller holding `account_changes`.
    async fn put_server_role(&self, actor: &str, id: &str, role: &str) -> Result<(), Refusal> {
        if !ROLES.contains(&role) {
            return Err((StatusCode::BAD_REQUEST, "invalid", "The role is owner, admin, member or guest.".into()));
        }
        let Some(p) = self.person(id) else { return Err((StatusCode::NOT_FOUND, "not_found", "No such person.".into())) };
        if self.read(|s| s.identity.provider_set_roles(id)) {
            return Err((StatusCode::CONFLICT, "provider", "The identity provider names this person's roles: change them there.".into()));
        }
        let then = crate::people::Authority::named(role).unwrap_or(crate::people::Authority::Guest);
        self.would_strand(id, crate::people::After::Role(then)).await?;
        let admin = matches!(role, "owner" | "admin");
        let now = self.accounts.try_role(id).await.map_err(crate::account_change::store_refusal)?;
        if admin != (now == Directory::Admin) {
            let directory = if admin { Directory::Admin } else { Directory::Member };
            self.accounts.set_role_as(id, directory, crate::accounts::Guard::Kernel).await.map_err(crate::account_change::store_refusal)?;
        }
        let roles = with_role(&p.roles, role);
        self.emit(actor, Ev::RolesSet { person: id.to_string(), roles }).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, "failed", format!("{e:#}")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Person;

    fn person(roles: &[&str]) -> Person {
        serde_json::from_value(serde_json::json!({ "id": "p", "roles": roles })).unwrap()
    }

    #[test]
    fn a_person_holds_one_of_the_four_and_keeps_the_rest() {
        assert_eq!(with_role(&["developer".into(), "admin".into()], "guest"), vec!["developer".to_string(), "guest".to_string()]);
        assert!(crate::people::rights(&person(&["guest"])).held_to_guest_limits());
        assert!(!crate::people::rights(&person(&["guest", "admin"])).held_to_guest_limits(), "an admin was held to a guest's limits");
    }
}
