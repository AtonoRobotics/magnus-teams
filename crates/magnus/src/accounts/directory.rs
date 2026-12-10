//! The server's own directory rows: adding a person, and the recovery
//! address. People named only in the config have no row until one is
//! written here, and without an address a recovery email never finds them.

use super::{key, valid_person_id, Accounts, Role, Status};
use anyhow::{Context, Result};

impl Accounts {
    /// Add a person to the server's own directory. Refuses a second
    /// person with the id, and one that cannot be a person id
    /// (`PERSON_ID_RULE`).
    pub async fn add_person(&self, id: &str, name: &str, email: Option<&str>) -> Result<()> {
        let id = key(id);
        anyhow::ensure!(valid_person_id(&id), "{}", super::PERSON_ID_RULE);
        let email = email.map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty());
        let mut g = self.client().await?;
        let c = g.as_mut().context("accounts connection")?;
        let tx = c.transaction().await?;
        tx.batch_execute("SELECT pg_advisory_xact_lock(hashtext('magnus-accounts'))").await?;
        if let Some(ref addr) = email {
            if tx.query_opt("SELECT 1 FROM public.account_people WHERE lower(email) = $1 LIMIT 1", &[addr]).await?.is_some() {
                anyhow::bail!("That email address is already used by another account.");
            }
        }
        let n = tx.execute("INSERT INTO public.account_people (person, name, email) VALUES ($1, $2, $3) ON CONFLICT (person) DO NOTHING", &[&id, &name, &email]).await?;
        anyhow::ensure!(n == 1, "{id} is already a person here");
        tx.commit().await?;
        self.refresh_local(c).await?;
        Ok(())
    }

    /// Set (or with `None`, clear) the address recovery emails go to.
    /// Someone named only in the config gets a directory row under `name`;
    /// an existing row keeps its name.
    pub async fn set_email(&self, id: &str, name: &str, email: Option<&str>) -> Result<()> {
        let id = key(id);
        anyhow::ensure!(valid_person_id(&id), "{}", super::PERSON_ID_RULE);
        let email = email.map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty());
        let mut g = self.client().await?;
        let c = g.as_mut().context("accounts connection")?;
        let tx = c.transaction().await?;
        tx.batch_execute("SELECT pg_advisory_xact_lock(hashtext('magnus-accounts'))").await?;
        if let Some(ref addr) = email {
            if tx.query_opt("SELECT 1 FROM public.account_people WHERE lower(email) = $1 AND person <> $2 LIMIT 1", &[addr, &id]).await?.is_some() {
                anyhow::bail!("That email address is already used by another account.");
            }
        }
        tx.execute("INSERT INTO public.account_people (person, name, email) VALUES ($1, $2, $3) ON CONFLICT (person) DO UPDATE SET email = EXCLUDED.email", &[&id, &name, &email])
            .await?;
        tx.commit().await?;
        self.refresh_local(c).await
    }

    /// Remove local directory, credential, authenticator, invite, and reset rows for
    /// a removed config-defined person while preserving their `disabled` status and role rows.
    pub async fn clear_credentials_for_disabled(&self, id: &str) -> Result<()> {
        let id = key(id);
        let mut g = self.client().await?;
        let c = g.as_mut().context("accounts connection")?;
        let tx = c.transaction().await?;
        tx.batch_execute("SELECT pg_advisory_xact_lock(hashtext('magnus-accounts'))").await?;
        for table in ["account_people", "account_passwords", "account_totp", "account_totp_steps", "account_invites", "account_reset_tokens"] {
            tx.execute(&format!("DELETE FROM public.{table} WHERE person = $1"), &[&id]).await?;
        }
        tx.commit().await?;
        self.refresh_local(c).await?;
        drop(g);
        self.clear_person_lockouts(&id).await;
        Ok(())
    }

    /// Read `person`'s status, failing on store/query errors rather than falling back to active.
    pub async fn try_status(&self, person: &str) -> Result<Status> {
        let person = key(person);
        let mut g = self.client().await.context("reach the account store")?;
        let c = g.as_mut().context("accounts connection")?;
        let _ = self.fresh_local(c).await;
        let row = c.query_opt("SELECT status FROM public.account_statuses WHERE person = $1", &[&person]).await.context("read account status")?;
        Ok(row.map(|r| Status::parse(r.get::<_, String>(0).as_str())).unwrap_or(Status::Active))
    }

    /// Read `person`'s directory role, failing on store/query errors rather than falling back to member.
    pub async fn try_role(&self, person: &str) -> Result<Role> {
        let person = key(person);
        let mut g = self.client().await.context("reach the account store")?;
        let c = g.as_mut().context("accounts connection")?;
        let _ = self.fresh_local(c).await;
        let row = c.query_opt("SELECT role FROM public.account_roles WHERE person = $1", &[&person]).await.context("read account role")?;
        Ok(row.map(|r| Role::parse(r.get::<_, String>(0).as_str())).unwrap_or(Role::Member))
    }

    /// Everyone whose account is recorded as turned off.
    pub async fn disabled(&self) -> Result<Vec<String>> {
        let mut g = self.client().await?;
        let Some(c) = g.as_mut() else { return Ok(vec![]) };
        let rows = c.query("SELECT person FROM public.account_statuses WHERE status = 'disabled' ORDER BY person", &[]).await?;
        Ok(rows.into_iter().map(|r| r.get(0)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{cfg, db};
    use super::super::Accounts;

    /// Someone with a password but no directory row (as the config's owner
    /// is) cannot be found by a recovery request until an address is set;
    /// then they can, a new address replaces the old, and clearing it stops
    /// recovery again.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_address_makes_a_config_person_recoverable() {
        let (_db, url) = db().await;
        let accounts = Accounts::open(&url, cfg()).await.unwrap();
        accounts.set_password("samuel", "the-first-password").await.unwrap();
        assert!(accounts.request_reset("owner@example.com").await.unwrap().is_none(), "found before any address was set");
        accounts.set_email("samuel", "Samuel", Some("Owner@Example.com ")).await.unwrap();
        assert_eq!(accounts.local_person("samuel").and_then(|p| p.email).as_deref(), Some("owner@example.com"));
        let r = accounts.request_reset("owner@example.com").await.unwrap().expect("the owner is now recoverable");
        assert_eq!(r.person, "samuel");
        accounts.set_email("samuel", "ignored", Some("new@example.com")).await.unwrap();
        assert_eq!(accounts.local_person("samuel").map(|p| p.name).as_deref(), Some("Samuel"), "an existing row lost its name");
        assert!(accounts.request_reset("owner@example.com").await.unwrap().is_none(), "the old address still recovers");
        accounts.set_email("samuel", "Samuel", None).await.unwrap();
        assert!(accounts.request_reset("new@example.com").await.unwrap().is_none(), "a cleared address still recovers");
    }
}
