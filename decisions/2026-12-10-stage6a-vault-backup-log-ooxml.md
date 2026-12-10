# Stage 6A: Harden Vault, Backups, Event Log, PgPool, Audit Tables, and OOXML/Artifacts

## Decision
Harden persistence, secret handling, backup integrity, event log completeness, PostgreSQL pooling/DDL privileges, and document parsing/generation in Stage 6A across `crates/magnus`:

1. **Vault (`vault.rs`, `state/vault.rs`, callers):**
   - Replace predictable `.tmp` paths in `write_private` with unique `0o600` `create_new` temporary files and parent-directory `fsync`; fix `Vault::open` key-creation TOCTOU via `create_new(true).mode(0o600)`.
   - Extract `unbind_map` and extend `unbind_all` to clear bindings in `revoking.json`, log seal failures in `seal_locked`, propagate `secrets.json` read/parse errors in `raw`, and retain `!their_secret` on `sealed` in `state::vault::Ledger::forget`.
   - Refuse `vault.remove` while sealed while tolerating corrupt individual entries, and add `vault.purge` (clears sealed and unsealed entries across both `secrets.json` and `revoking.json` without decrypting) for delete/erasure paths.

2. **Backups (`backup.rs`):**
   - Create backup key files with `0o700` parent directory and `create_new(true).mode(0o600)`; reject empty or invalid base64 salts in `check()` and `restore()`; fix `database()` URL password encoding with `percent_encoding` so `+` and `&` survive intact; enforce `0o700` on backup directories.
   - Reject option-like `-*` rsync destinations, pass `--`, and enable `.kill_on_drop(true)` in `mirror()`.
   - Include `person_erased` sequences in scrub markers, synchronize `mirror()` and `prune` under the `backing_up()` lock (recording failed off-host scrub syncs as pending), and verify `sealed` and `revoking.json` during `restore()`.

3. **Event Log, Content Owners & Audit Ledgers (`events*.rs`, `safety.rs`, `query_gate.rs`, `log.rs`, `log/migrate.rs`, `pg_pool.rs`, `recall.rs`, `computer/egress/audit.rs`, `state/work.rs`):**
   - Register `notice`, `reviewer_reply`, and `safety_blocked` content fields with `#[serde(default)]` where needed, include missing `Ev::run()` variants, log persistence errors in `remember_blocked`, and fail closed when `QueryGateRecorded` byte-budget persistence fails.
   - Make `log::output()` return `Ok(None)` when `c.body` (with store) or `data_b64` is absent, and switch `run_events()` to `parse_event()`.
   - Reject NUL bytes in `sql_password()`, verify least-privilege constraints across both `public.events` and `public.computer_egress` (with `NOREPLICATION` and `REVOKE ALL` before `GRANT`), switch egress audit from a single-client mutex to `PgPool`, add `PG_POOL_ACQUIRE_TIMEOUT_SECS = 15` / `PG_CONNECT_TIMEOUT_SECS = 10` + `dirty` rollback guard + `PooledTransaction` helpers (`transaction`, `read_only_transaction`), and resolve content owners for `outside_agent`, `staged`, `spend`, and co-edited `artifact` events in both SQL and Rust state.

4. **Artifacts, PDF & OOXML (`artifact/**`, `ui/deck.rs`):**
   - Return `None` from `Body::from_content` when content payloads are absent, protect binary `Body` on empty `Edited` events, and apply explicit upload body size limits on artifact HTTP routes.
   - Bound OOXML ZIP entry counts, cumulative uncompressed bytes, aliased local offsets, local header bounds, sheet columns/rows, workbook sheets, deck slides, and DOCX charts; fix XML comment/CDATA/self-closing/attribute parsing; strip illegal XML 1.0 characters; restrict DOCX hyperlinks to `http://`, `https://`, and `mailto:`; validate embedded chart XML against DTDs/entities; clamp PDF list nesting at `MAX_LIST_LEVEL`; escape newlines/carriage returns in `pdf_text()`; select the trailing `MagnusDoc` marker in `pdf::read()`.

## Reason
Prevent secret leakage and key/file races on disk, avoid silent corruption or resurrection of deleted/erased secrets across backups and event logs, guarantee fail-closed PostgreSQL pool/audit/budget semantics, ensure GDPR/erasure content-owner tracking covers all content-bearing events, and eliminate ZIP-bomb/OOM/XML/PDF injection vectors in user- and agent-supplied documents.
