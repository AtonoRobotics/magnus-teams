//! The two rules every new password meets, in one place: it is long
//! enough, and it is stored as an Argon2id hash with a fresh salt.

use anyhow::Result;
use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::Semaphore;

/// Maximum concurrent Argon2 hashes or verifications across auth paths.
const MAX_CONCURRENT_ARGON2: usize = 8;
/// Maximum wait for an Argon2 worker slot before failing fast.
const ARGON2_QUEUE_WAIT_SECS: Duration = Duration::from_secs(10);

static ARGON2_SLOTS: OnceLock<Semaphore> = OnceLock::new();

fn argon2_slots() -> &'static Semaphore {
    ARGON2_SLOTS.get_or_init(|| Semaphore::new(MAX_CONCURRENT_ARGON2))
}

/// Refuse a password shorter than `min` characters (characters, not
/// bytes). Every path that sets a password judges it here, before it
/// touches anything, so a short one spends no invitation, recovery or
/// attempt.
pub(super) fn long_enough(password: &str, min: usize) -> Result<()> {
    anyhow::ensure!(password.chars().count() >= min, "a password needs at least {min} characters");
    Ok(())
}

/// The PHC string to store for `password`: Argon2id, default parameters,
/// a fresh salt each time.
pub(super) fn hash(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default().hash_password(password.as_bytes(), &salt).map_err(|e| anyhow::anyhow!("hash: {e}"))?.to_string())
}

/// Verify `password` against `phc`, using a throwaway hash when absent so timing does not leak existence.
pub(super) fn verify_sync(phc: Option<&str>, password: &str) -> bool {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let dummy = DUMMY.get_or_init(|| {
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default().hash_password(salt.as_str().as_bytes(), &salt).map(|h| h.to_string()).unwrap_or_default()
    });
    PasswordHash::new(phc.unwrap_or(dummy)).map(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok()).unwrap_or(false)
}

async fn run_slot<F, R>(slots: &Semaphore, wait: Duration, f: F) -> Result<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let _permit =
        tokio::time::timeout(wait, slots.acquire()).await.map_err(|_| anyhow::anyhow!("authentication workers busy"))?.map_err(|_| anyhow::anyhow!("argon2 slots closed"))?;
    tokio::task::spawn_blocking(f).await.map_err(|e| anyhow::anyhow!("argon2 worker task: {e}"))
}

/// Compute an Argon2id PHC hash on the blocking pool with bounded concurrency.
pub(super) async fn hash_async(password: &str) -> Result<String> {
    let password = password.to_string();
    run_slot(argon2_slots(), ARGON2_QUEUE_WAIT_SECS, move || hash(&password)).await?
}

/// Verify a password against an optional PHC hash on the blocking pool with bounded concurrency.
pub(super) async fn verify_async(phc: Option<&str>, password: &str) -> Result<bool> {
    let phc = phc.map(str::to_string);
    let password = password.to_string();
    run_slot(argon2_slots(), ARGON2_QUEUE_WAIT_SECS, move || verify_sync(phc.as_deref(), &password)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use argon2::password_hash::{PasswordHash, PasswordVerifier};

    #[test]
    fn a_password_is_long_enough_from_the_minimum_counted_in_characters() {
        assert!(long_enough("123456789", 10).is_err(), "one short passed");
        assert!(long_enough("1234567890", 10).is_ok(), "exactly the minimum was refused");
        // Ten characters, twenty bytes: characters count.
        assert!(long_enough("éééééééééé", 10).is_ok(), "bytes were counted, not characters");
        assert!(long_enough("ééééééééé", 10).is_err(), "nine characters of two bytes passed");
        let said = long_enough("short", 10).unwrap_err().to_string();
        assert_eq!(said, "a password needs at least 10 characters", "the refusal's wording changed");
    }

    #[test]
    fn a_hash_is_argon2id_salted_and_verifies() {
        let one = hash("a-long-password").unwrap();
        let two = hash("a-long-password").unwrap();
        assert!(one.starts_with("$argon2id$"), "not Argon2id: {one}");
        assert_ne!(one, two, "two hashes of one password share a salt");
        let parsed = PasswordHash::new(&one).unwrap();
        assert!(Argon2::default().verify_password(b"a-long-password", &parsed).is_ok(), "the hash does not verify its password");
        assert!(Argon2::default().verify_password(b"another-password", &parsed).is_err(), "the hash verifies another password");
        assert!(verify_sync(Some(&one), "a-long-password"));
        assert!(!verify_sync(Some(&one), "another-password"));
        assert!(!verify_sync(None, "a-long-password"));
    }

    #[tokio::test]
    async fn async_hash_and_verify_round_trip_and_respect_semaphore_bound() {
        let h = hash_async("a-long-password").await.unwrap();
        assert!(verify_async(Some(&h), "a-long-password").await.unwrap());
        assert!(!verify_async(Some(&h), "wrong-password").await.unwrap());
        assert!(!verify_async(None, "a-long-password").await.unwrap());

        let sem = Semaphore::new(2);
        let p1 = sem.acquire().await.unwrap();
        let p2 = sem.acquire().await.unwrap();
        let busy = run_slot(&sem, Duration::from_millis(25), || 1).await;
        assert!(busy.is_err());
        drop(p1);
        assert_eq!(run_slot(&sem, Duration::from_millis(500), || 42).await.unwrap(), 42);
        assert_eq!(sem.available_permits(), 1);
        drop(p2);
        assert_eq!(sem.available_permits(), 2);
    }
}
