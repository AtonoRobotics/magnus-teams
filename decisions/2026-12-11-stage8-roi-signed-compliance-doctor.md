# Stage 8: Business ROI Telemetry, Ed25519 Signed Compliance Bundles, SIEM NDJSON Export, and Production Preflight Doctor

## Context

Stages 1–7 hardened model routing and cost triage, policy boundary synthesis, remote MCP/OpenAPI integrations, hybrid RRF/HNSW/entity-graph retrieval, semantic desktop control (`AT-SPI2`/CDP and virtual Xvfb displays), compiled crash-resumable workflows, and multi-channel + Zero-PII Web Push reachability. Operators adopting Magnus in production still lacked privacy-preserving executive ROI and autonomy telemetry, cryptographically signed compliance evidence packs with hash-chained SIEM log export, and a unified production readiness preflight across both CLI and Admin UI.

Stage 8 introduces `GET /v1/admin/roi`, Ed25519-signed compliance evidence bundles and SHA-256 hash-chained SIEM NDJSON audit exports (`/v1/admin/compliance/{public-key,bundle}`, `/v1/admin/audit/ndjson`), live and offline preflight checks (`GET /v1/admin/doctor`, `magnus doctor --config <file> [--json]`), Admin UI panels, and cross-stage Stage 1–8 integration tests.

## Choices

1. **Privacy-Preserving ROI & Autonomy Telemetry (`crates/magnus/src/admin_app/roi.rs`, `rules.rs`, `channels/mod.rs`, `web_push/mod.rs`, `state/erasure.rs`)**
   - Added pure aggregate projection `roi::compute` and `GET /v1/admin/roi` behind `admin_app::guard` with strict finite range validation (`hourly_rate_usd` in `0..=1000`, `minutes_per_task` / `minutes_per_workflow` in `0.5..=240`, `YYYY-MM` month bounds).
   - Counts completed/failed/cancelled/scheduled tasks, compiled workflow runs and zero-LLM vs LLM step ratios, boundary decisions (`"allow" | "auto_allow"`, `"ask" | "stage"`, `"deny" | "block"`), active rule usage (`Ledger::count_live`), inbox approval turnaround, channel bindings/answers, Web Push device counts, model spend (`spend::month::spent`), estimated hours/USD saved, and net ROI multiple without ever exposing prompts, task text, messages, or secrets.
   - Respects person erasure (`Forget` drops personal tasks, rules, channel bindings, and push subscriptions while financial spend totals stay accounted in `spend::book`).

2. **Canonical Ed25519 Compliance Evidence Pack & Hash-Chained SIEM NDJSON (`crates/magnus/src/admin_app/compliance.rs`, `security.rs`)**
   - Persists an Ed25519 PKCS#8 signing keypair in `Vault` (`COMPLIANCE_KEY_SECRET`, lazily generated once under synchronization) and exposes `GET /v1/admin/compliance/public-key`, `GET /v1/admin/compliance/bundle`, and `GET /v1/admin/audit/ndjson`.
   - Builds chronological SHA-256 hash-chained audit entries (`entry_hash(&ChainedAuditEntry)` over canonical JSON linked from `GENESIS_HASH_HEX` through `head_hash`, capped at `MAX_AUDIT_CHAIN_ENTRIES = 10_000`), signs `CompliancePayload` via canonical JSON serialization (`crate::boundary::canonical` + `payload_sha256`), and provides offline `verify_bundle` verification detecting posture, audit entry, digest, and signature tampering.
   - Audits compliance bundle and SIEM NDJSON exports before payload assembly (`mount::audited`), validates RFC 3339 `since`/`until` bounds (`TimeBounds`), and logs internal errors server-side while returning sanitized error responses.

3. **Production Preflight Doctor (`crates/magnus/src/doctor.rs`, `admin_app/operations.rs`, `cli.rs`)**
   - Implemented shared diagnostics (`doctor::run_live` on booted `Kernel` and `doctor::run_cli` offline from `Config`) checking HTTPS `[server] public_url` (redacted via `safe_public_origin` to strip userinfo, paths, and queries), private network isolation, model/tier routing, catalog routine workflows (`routines::load` + `workflow::validate_spec`), browser/computer isolation, vault decryption integrity, Postgres + `pgvector` reachability (credentials masked by `safe_db_target`), GDPR retention ceiling (`PURGE_WINDOW_DAYS`), OIDC / 2FA + lockout identity posture, all configured channels (`telegram`, `slack`, `email_cc`, `msteams`, `whatsapp`), and Web Push VAPID keys.
   - Added `magnus doctor --config <file> [--json]` printing formatted area/id/summary/remediation rows or JSON and exiting non-zero when `report.fail > 0`.

4. **Desktop Admin UI Wiring & Automated Verification (`desktop/ui/{server.js,admin-overview.js,admin-security.js,admin-ops.js}`, `desktop/tests/stage8-admin-roi-compliance-check.mjs`, `server-check.mjs`, `crates/magnus/src/stage8_tests.rs`)**
   - Exposed `Server.admin.{roi, compliancePublicKey, complianceBundle, auditNdjson, doctor}` and verified them in `desktop/tests/server-check.mjs` (`337` calls).
   - Added the Overview `"roi"` card (all dynamic fields HTML-escaped via `esc`), Security SIEM NDJSON and signed compliance bundle download actions (preserving active filter parameters), and Operations `[data-ops-doctor]` readiness card (degrading gracefully when absent), reusing existing stylesheet rules (`14 sheets, 1808 rules`).
   - Added 4 end-to-end integration and security tests in `crates/magnus/src/stage8_tests.rs` covering non-admin `403` enforcement, ROI computation/privacy/range checks/erasure, Ed25519 compliance & SIEM NDJSON verification/tamper detection, doctor redaction, and Stages 1–8 cross-stage pipeline checks.

## Consequences & Verification

- **Positive:** Teams get privacy-safe executive ROI reporting, cryptographically verifiable compliance evidence packs and hash-chained SIEM streams, and preflight readiness checks across CLI and Admin UI without introducing hardcoded secrets, Clippy regressions, or UI style drift.
- **Verification observed:**
  - Targeted Stage 8 / Admin / Doctor suite (`task-6897` after final Clippy cleanup): `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -j 1 -p magnus --lib -- stage8_tests admin_app:: doctor::` -> **57 passed; 0 failed; 0 ignored; 0 warnings** (`50.66s`).
  - Full `magnus --lib` suite (`task-6856` + isolated contention re-run): **1,657 passed** on 8-way parallel run + isolated `shared::coedit::records::tests::many_records_merge_in_linear_time` **1 passed** in `3.92s` (**1,658 total passed; 0 failed; 1 ignored**).
  - Remaining workspace crates (`task-6862`): `cargo test --locked -j 1 --workspace --exclude magnus --lib --bins` -> exited `0` (`magnus-guest` 26/26, `magnus-local` 33/33, `magnus-local-proto` 3/3, `magnus-microsoft-365` 2/2, `magnus-quickbooks` 1/1, `magnus-scratch` 10/10, `magnus-shopify` 13/13, `magnus-slack` 5/5, `magnus-stripe` 1/1, `magnus-xero` 1/1).
  - Workspace compilation check (`task-6866`): `cargo check --locked --tests --workspace` -> exited `0` (`0` warnings).
  - Clippy ratchet (`task-6893`): `sh ci/ratchet.sh clippy` -> exited `0`, `clippy warnings: 2 (baseline 2, ci/clippy-baseline)` (`0` new warnings).
  - Static, ratchet, CI, JS, and protected-path checks (`task-6904`): `cargo fmt --all --check`, `sh ci/ratchet.sh size`, `sh ci/ratchet.sh retired` (`retired teams: 261 left`, 0 regression), `sh ci/ratchet.sh tokens`, `sh ci/no-scripts.sh`, all `ci/*-check.sh`, all `desktop/tests/*-check.mjs` (including `stage8-admin-roi-compliance-check.mjs`, `server-check.mjs`, `admin-overview-check.mjs`, `admin-security-check.mjs`, `admin-ops-check.mjs`, and `stylesheet-check.mjs`), and `git diff --name-only HEAD -- tests/invariants .claude Cargo.lock` -> all exited `0`.
