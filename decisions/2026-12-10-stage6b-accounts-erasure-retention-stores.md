# Stage 6B: accounts, lockout, invite links, erasure, retention, connector stores, and memory bounds

Stage 6B resolves security, correctness, and data-integrity gaps across identity lifecycle, access control, GDPR erasure, retention sweeps, external OAuth/store callbacks, and memory bounds.

## Decisions and rationale

1. **Accounts directory & email uniqueness (`accounts/directory.rs`, `accounts/tokens.rs`, `account_change.rs`, `account_removal.rs`):**
   - `add_person`, `set_email`, and `invite_person` normalize emails (`trim().to_lowercase()`) and reject duplicates inside the `magnus-accounts` advisory-locked transaction, returning `409 Conflict` (`email_taken`) from account change routes.
   - `request_reset_at` fetches `LIMIT 2` and refuses ambiguous resets if legacy data contains multiple accounts with the same email rather than picking arbitrarily.
   - Account mutations (`account_removal`, `account_change`) acquire the `account_changes` lock before existence checks, reject `withdraw_invitation` on config-defined accounts, and call `clear_credentials_for_disabled` when removing config-defined people so their email, password, TOTP secret/steps, invites, and reset tokens are scrubbed while preserving `disabled` status and role rows.

2. **Fail-closed account reads & token transitions (`accounts.rs`, `people/strand.rs`, `admin_app/roles.rs`, `api/sign_in.rs`, `passwords.rs`):**
   - Added `try_status` and `try_role` to propagate DB errors rather than silently substituting `Status::Invited` or `Role::Member` on transient failures. `Accounts::status()` fails closed to `Status::Disabled` for non-try callers; `turned_off` returns `503 Service Unavailable` on DB error.
   - Normalized `person` keys in `is_local_fresh`.
   - Made `set_temporary_password`, `invite_again`, and `enroll_totp` transactional under advisory lock, clearing stale `account_reset_tokens` on password changes and stale `account_totp_steps` + `pending_totp` on TOTP re-enrollment, and re-checking `Disabled` status inside `choose_password_counted`.

3. **Atomic lockout reservation & bounded signup counters (`accounts/lockout.rs`, `accounts/lockout_store.rs`, `accounts/check.rs`):**
   - Replaced check-then-increment async lockout checks with synchronous `begin_attempt` + `forgive(counter, prev_until, policy)` so concurrent guessing cannot bypass `lockout_failures`.
   - Preserved active lock deadlines when forgiving with `prev_until == None` if failures remain at or above `lockout_failures`, anchored `e.first = now` on slow pre-threshold lock triggers, and bounded `signup:` counters at `MAX_SIGNUP_COUNTERS = 4096`.
   - Serialized `keep_counters` persistence reads and writes under `lockout_sync`.

4. **Session liveness & single-bind device binding (`accounts/sessions.rs`):**
   - Filtered `signed_in` and `sessions_of` through `rules::session_live` so idle-expired and `Disabled` sessions are excluded alongside `session()`.
   - Restricted `bind_session_device` with `AND device IS NULL` so an existing device binding cannot be overwritten.

5. **Invite links (`account_links.rs`):**
   - Re-validated issuer existence, `Active` status, valid role, and `may_give_role` on both link display (`page`) and redemption (`create`), and dropped unspent links from erased issuers in `Forget`.
   - Acquired `SPENDING` before `signup()`, rolled back created local accounts on failure, and recorded `Used` + `RolesSet` atomically in `emit_all`.

6. **GDPR erasure completeness & non-leakage (`state/erasure.rs`, `state.rs`, `forget.rs`, `a2a/ledger.rs`, `computer/{identity.rs,one.rs}`, `devices.rs`, `person_stores.rs`, `person_admin.rs`):**
   - Tracked zero-content `PersonErased` events via SHA-256 `erased_id_hashes` so `Erasures::contains` prevents ID reuse without retaining plaintext IDs or shifting `state_canonical_pinned.txt` `by_person`.
   - Preserved trashed retired memory IDs in `live_mem` so erasing one person never un-retires another person's trashed memories.
   - Retained `agent_owners` across `a2a::Change::Disconnected` so project-targeted inbound tasks of disconnected agents are still forgotten when the owner is erased.
   - Included `Role::Identity` VMs + identity secrets, computer CA/surrogate secrets, outside-agent credentials/inbound keys, paired devices, `account_lockouts` (`signup:` excluded), and `vault.revoking` in erasure and backup scrubbing; added `account_machine_codes` to `NEVER_KEPT`; synchronized `person_stores::record()` with `RECORD_LOCK`.

7. **Trash & retention integrity (`state/trash.rs`, `trash.rs`, `config/load.rs`, `backup.rs`, `admin_app/retention.rs`):**
   - Stored `run_id` inside `Held::Entry` so `a:<task>` trash holdings survive parent thread deletion.
   - Refused re-trashing already-trashed, hidden, or gone items in `may_trash`.
   - Bounded `[backup] keep_days` (`RETENTION_DAYS_MIN..=BACKUP_DAYS_MAX`) and `[trash] keep_days` (`0..=TRASH_DAYS_MAX`), clamped getters at runtime, and serialized `sweep_retention()` pruning under `backing_up()` with off-host mirroring even when trash purging reports an error.

8. **Connector stores & memory topic bounds (`connectors/*`, `memory_index.rs`):**
   - Disallowed `"primary"` and `"default"` in `AccountSlot::parse`.
   - Enforced `MAX_CALLBACK_SKEW_SECS = 600` on Shopify callback timestamps and bound verified store callbacks to the signed `code` via `signed_code: Option<String>`.
   - Scoped `store_sign_ins` by app and non-lapsed tokens so stale lapsed tokens neither block other apps nor block `uninstall`, used `disconnect_local` + `note_erased_secrets` + background `scrub_backups()` on `shop/redact`, and bounded memory topics to `MAX_MEMORY_TOPIC_CHARS = 64` without control characters.
