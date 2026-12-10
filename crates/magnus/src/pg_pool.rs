//! Lightweight bounded Postgres connection pool (zero extra crates).
//!
//! Replaces single-connection `tokio::sync::Mutex<Option<Client>>` bottlenecks
//! in `Recall`, `Accounts`, and `knowledge_index::Index` so concurrent users
//! never head-of-line block behind a single connection.

use anyhow::{Context, Result};
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_postgres::{Client, Transaction};

/// Maximum time a caller waits for a Postgres pool slot.
const PG_POOL_ACQUIRE_TIMEOUT_SECS: u64 = 15;
/// Maximum time a caller waits to establish a new Postgres connection.
const PG_CONNECT_TIMEOUT_SECS: u64 = 10;

/// A bounded pool of `tokio_postgres::Client` connections to one database URL.
pub(crate) struct PgPool {
    url: String,
    idle: Arc<Mutex<Vec<Client>>>,
    permits: Arc<Semaphore>,
}

/// A checked-out connection that returns to the pool's idle list on drop
/// unless it has closed or was cancelled mid-transaction.
pub(crate) struct PooledClient {
    client: ManuallyDrop<Client>,
    idle: Arc<Mutex<Vec<Client>>>,
    dirty: bool,
    _permit: OwnedSemaphorePermit,
}

/// Transaction wrapper that marks the underlying pooled connection clean on commit/rollback.
pub(crate) struct PooledTransaction<'a> {
    tx: Transaction<'a>,
    dirty: &'a mut bool,
}

impl<'a> Deref for PooledTransaction<'a> {
    type Target = Transaction<'a>;
    fn deref(&self) -> &Transaction<'a> {
        &self.tx
    }
}

impl<'a> DerefMut for PooledTransaction<'a> {
    fn deref_mut(&mut self) -> &mut Transaction<'a> {
        &mut self.tx
    }
}

impl<'a> PooledTransaction<'a> {
    pub(crate) async fn commit(self) -> std::result::Result<(), tokio_postgres::Error> {
        self.tx.commit().await?;
        *self.dirty = false;
        Ok(())
    }

    pub(crate) async fn rollback(self) -> std::result::Result<(), tokio_postgres::Error> {
        self.tx.rollback().await?;
        *self.dirty = false;
        Ok(())
    }
}

impl Deref for PooledClient {
    type Target = Client;
    fn deref(&self) -> &Client {
        &self.client
    }
}

impl PooledClient {
    /// Start a transaction, marking the connection dirty until committed or rolled back.
    pub(crate) async fn transaction(&mut self) -> std::result::Result<PooledTransaction<'_>, tokio_postgres::Error> {
        self.dirty = true;
        let tx = self.client.transaction().await?;
        Ok(PooledTransaction { tx, dirty: &mut self.dirty })
    }

    /// Start a read-only transaction, marking the connection dirty until committed or rolled back.
    pub(crate) async fn read_only_transaction(&mut self) -> std::result::Result<PooledTransaction<'_>, tokio_postgres::Error> {
        self.dirty = true;
        let tx = self.client.build_transaction().read_only(true).start().await?;
        Ok(PooledTransaction { tx, dirty: &mut self.dirty })
    }
}

impl Drop for PooledClient {
    fn drop(&mut self) {
        // SAFETY: `self.client` is only taken once, here in `Drop`.
        let client = unsafe { ManuallyDrop::take(&mut self.client) };
        if !self.dirty && !client.is_closed() {
            self.idle.lock().unwrap_or_else(|e| e.into_inner()).push(client);
        }
    }
}

impl PgPool {
    pub(crate) fn new(url: impl Into<String>, max_conns: usize) -> PgPool {
        let cap = max_conns.max(1);
        PgPool { url: url.into(), idle: Arc::new(Mutex::new(Vec::with_capacity(cap))), permits: Arc::new(Semaphore::new(cap)) }
    }

    pub(crate) fn with_initial(url: impl Into<String>, max_conns: usize, initial: Client) -> PgPool {
        let pool = PgPool::new(url, max_conns);
        pool.idle.lock().unwrap_or_else(|e| e.into_inner()).push(initial);
        pool
    }

    /// Borrow an open connection from the pool, opening a new one when none is idle.
    pub(crate) async fn get(&self) -> Result<PooledClient> {
        let permit = tokio::time::timeout(Duration::from_secs(PG_POOL_ACQUIRE_TIMEOUT_SECS), self.permits.clone().acquire_owned())
            .await
            .context("timed out waiting for a Postgres pool slot")?
            .context("pg pool closed")?;
        let existing = {
            let mut idle = self.idle.lock().unwrap_or_else(|e| e.into_inner());
            let mut found = None;
            while let Some(c) = idle.pop() {
                if !c.is_closed() {
                    found = Some(c);
                    break;
                }
            }
            found
        };
        let client = match existing {
            Some(c) => c,
            None => tokio::time::timeout(Duration::from_secs(PG_CONNECT_TIMEOUT_SECS), crate::log::connect(&self.url)).await.context("timed out connecting to Postgres")??,
        };
        Ok(PooledClient { client: ManuallyDrop::new(client), idle: self.idle.clone(), dirty: false, _permit: permit })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_clamps_minimum_capacity_to_one() {
        let p = PgPool::new("postgres://localhost/db", 0);
        assert_eq!(p.permits.available_permits(), 1);
        let p8 = PgPool::new("postgres://localhost/db", 8);
        assert_eq!(p8.permits.available_permits(), 8);
    }

    #[tokio::test]
    async fn exhausted_pool_times_out_or_fails_without_blocking_indefinitely() {
        let p = PgPool::new("postgres://127.0.0.1:1/db", 1);
        let err = p.get().await.err().unwrap();
        assert!(!err.to_string().is_empty());
    }

    #[tokio::test]
    async fn uncommitted_transaction_discards_connection_while_commit_and_rollback_return_it() {
        let url = std::env::var("MAGNUS_TEST_PG").unwrap_or_else(|_| "postgres://postgres:magnus_dev@127.0.0.1:54340/postgres".into());
        let pool = PgPool::new(&url, 1);

        {
            let mut c = pool.get().await.unwrap();
            let tx = c.transaction().await.unwrap();
            assert!(tx.query_one("SELECT 1/0", &[]).await.is_err());
            drop(tx);
        }
        assert_eq!(pool.idle.lock().unwrap().len(), 0);

        {
            let mut c = pool.get().await.unwrap();
            let tx = c.transaction().await.unwrap();
            let row = tx.query_one("SELECT 1", &[]).await.unwrap();
            assert_eq!(row.get::<_, i32>(0), 1);
            tx.commit().await.unwrap();
        }
        assert_eq!(pool.idle.lock().unwrap().len(), 1);

        {
            let mut c = pool.get().await.unwrap();
            let tx = c.transaction().await.unwrap();
            let _ = tx.query_one("SELECT 1/0", &[]).await;
            tx.rollback().await.unwrap();
        }
        assert_eq!(pool.idle.lock().unwrap().len(), 1);
    }
}
