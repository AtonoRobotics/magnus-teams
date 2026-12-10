# Stage 7A: Concurrency Hazards, Pool Tracking, Argon2/Rate-Limit DoS, and Sweep Hot Paths

Date: 2026-12-10

## Decisions

1. **Enforce Postgres transaction dirty-tracking through `PooledClient::transaction` (H2):**
   - Removed `PooledClient::as_mut()` and `impl DerefMut for PooledClient` in `pg_pool.rs`, and migrated all `Accounts` query and transaction sites (`accounts.rs`, `accounts/check.rs`, `accounts/password.rs`, `accounts/tokens.rs`, `accounts/directory.rs`, `accounts/sessions.rs`, `accounts/lockout_store.rs`, `accounts/credentials.rs`) to shared `&g` derefs or `g.transaction().await?`.
   - Uncommitted dropped `PooledTransaction` instances now leave `dirty = true` so `PooledClient::drop` discards broken or `IN FAILED SQL TRANSACTION` connections rather than returning them to the pool.

2. **Offload and bound Argon2id work outside Tokio workers, DB connections, and advisory locks (H1):**
   - Replaced `Accounts::password_ok` and inline `phc::hash` calls with bounded `phc::hash_async` and `phc::verify_async` (`MAX_CONCURRENT_ARGON2 = 8`, `ARGON2_QUEUE_WAIT_SECS = 10s`) on `tokio::task::spawn_blocking`.
   - Moved password hashing and verification outside Postgres connections and `pg_advisory_xact_lock` transactions across `choose_password_counted`, `accept_at`, `confirm_reset_at`, `set_password`, `set_temporary_password`, `change_password`, and `check`. Overload wait errors forgive lockout attempts instead of locking users out.

3. **Bound IP rate-limit maps and rate-limit password endpoints (H3):**
   - Replaced process-global unbounded `OnceLock` IP maps in `api/sign_in.rs` with kernel-scoped `SignInLimits` backed by `RateWindow` (`MAX_TRACKED_RATE_IPS = 4096`, periodic sweep, and batch eviction that drops unsaturated entries before saturated ones so spoofed-IP floods cannot un-rate-limit blocked attackers).
   - Added per-IP rate limiting (`MAX_PASSWORD_REQUESTS_PER_IP = 40`) to `/v1/sign-in` and `/v1/password`.

4. **Eliminate lost wakeup in `spend::holds::Holds::admit` (H4):**
   - Pinned and called `.enable()` on `self.released.notified()` before locking `self.held`, preventing missed `notify_waiters()` wakeups when an in-flight hold drops between mutex release and `.await`.

5. **Cache unchanged Vault reads and batch 500ms sweep hot paths (H5):**
   - Added stat-validated (`VaultStamp`: modified time, byte length, inode, ctime) in-memory caching to `Vault::read_all` and `write_all` so polling checks avoid re-reading and parsing `secrets.json` when unchanged.
   - Refactored `Kernel::poll_due` to collect pollable connectors once outside the person loop and evaluate `last_polled` due state in a single read lock before invoking `connected()` / `watch_account()`.
   - Refactored `Kernel::review_due` into one batched `self.read` pass pre-grouping schedules, commitments, open items, approvals, and ended tasks per active person.
   - Refactored `schedule_sweep::holds` from `O(Sc * T)` per-schedule scans to a single `O(T + Sc)` pass over `s.tasks`.

6. **Bound TLS listener handshakes and timeouts (H6):**
   - Bounded concurrent pending handshake/redirect tasks in `tls::Listener::bind` with `MAX_PENDING_TLS_HANDSHAKES = 256` and added explicit timeouts for accept-channel handoff (`TLS_HANDOFF_WAIT_SECS = 5s`) and plain-HTTP redirect writes (`PLAIN_REDIRECT_WRITE_SECS = 5s`).

7. **Prevent global `Brokered` launch stalls and proxy reject task growth (H7):**
   - Added bounded per-`(connector, account)` start locks (`MAX_BROKERED_START_LOCKS = 256`) so `Brokered::instance` drops `self.instances` across image prep/boot and re-checks the stop fence before inserting; offloaded `.cpio` read, SHA-256 verification, and `vm.json`/image writes to `spawn_blocking` with clean directory teardown on failure.
   - Bounded proxy 503 reject spawns (`MAX_PROXY_REJECT_TASKS = 64`) with a `500ms` write timeout.

8. **Prevent TOCTOU burst bypass in `Devices::issue` and bound SSE/session middleware overhead (M5, M1):**
   - Added RAII `in_flight` slot reservation across `cloudflare_sign` and pruned expired `issued` timestamps in `Devices::issue`.
   - Added `SseSlots` / `SsePermit` (`MAX_SSE_PER_PERSON = 16`, `MAX_SSE_TOTAL = 512`) on `/v1/events` and `/v1/tasks/{id}/live`.
   - Added per-request `ResolvedCaller` caching across `require_device_cert`, `settings_gate::gate`, `admin_app::guard`, `extract::{Caller, Owner, Developer, AppSession}`, and `shared::caller::Member`.
   - Bounded `admin_app::guard::STEPPED_UP` to `MAX_STEPPED_UP_SESSIONS = 1024`.
