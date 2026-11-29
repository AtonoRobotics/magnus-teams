//! A person's role in a shared project. The one who shares it owns it, and
//! everyone they bring in is a member or a guest (the owner, 2026-11-29:
//! "Project owner is the one who shares it. No admin.").
//!
//! Older releases also had an admin role. What they recorded is read in the
//! narrower of the two readings, so nobody gains a right from it: an admin
//! someone was is a member now, and an app opened to admins is open to the
//! owner alone (`connector_roles`).

use serde::{Deserialize, Deserializer, Serialize};

/// Lower roles come first. A ceiling is the lower of two.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Guest,
    Member,
    Owner,
}

/// The role names older releases also wrote, and what each reads as.
fn read(name: &str, admin: Role) -> Option<Role> {
    match name {
        "guest" => Some(Role::Guest),
        "member" => Some(Role::Member),
        "owner" => Some(Role::Owner),
        "admin" => Some(admin),
        _ => None,
    }
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Role, D::Error> {
        let name = String::deserialize(d)?;
        read(&name, Role::Member).ok_or_else(|| serde::de::Error::unknown_variant(&name, &["guest", "member", "owner"]))
    }
}

/// Who an app is open to in a project, as recorded: an older release's
/// admins are its owner, never its members.
pub(crate) fn connector_roles<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Role>, D::Error> {
    let names = Vec::<String>::deserialize(d)?;
    let mut roles =
        names.iter().map(|n| read(n, Role::Owner).ok_or_else(|| serde::de::Error::unknown_variant(n, &["guest", "member", "owner"]))).collect::<Result<Vec<Role>, D::Error>>()?;
    roles.sort();
    roles.dedup();
    Ok(roles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_are_ordered_from_the_least() {
        assert!(Role::Guest < Role::Member && Role::Member < Role::Owner);
    }

    /// An admin an older release recorded is a member, and an app it
    /// opened to admins is open to the owner alone: nobody gains a right.
    #[test]
    fn an_older_admin_reads_as_the_narrower_role() {
        let r: Role = serde_json::from_value(serde_json::json!("admin")).unwrap();
        assert_eq!(r, Role::Member);
        #[derive(Deserialize)]
        struct Grant {
            #[serde(deserialize_with = "connector_roles")]
            roles: Vec<Role>,
        }
        let g: Grant = serde_json::from_value(serde_json::json!({ "roles": ["admin", "owner"] })).unwrap();
        assert_eq!(g.roles, vec![Role::Owner]);
        let g: Grant = serde_json::from_value(serde_json::json!({ "roles": ["member", "admin", "owner"] })).unwrap();
        assert_eq!(g.roles, vec![Role::Member, Role::Owner]);
        assert_eq!(serde_json::to_value(Role::Member).unwrap(), serde_json::json!("member"));
        assert!(serde_json::from_value::<Role>(serde_json::json!("boss")).is_err());
    }
}
