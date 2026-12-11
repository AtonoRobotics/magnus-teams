# Stage 8: CI/CD, Release Pipeline, and Supply-Chain Hardening

Date: 2026-12-10

## Decisions

1. **Workflow integrity, action pinning, and least privilege (C3, C4):**
   - Pinned every `uses:` step in `.github/workflows/fast.yml` and `.github/workflows/release.yml` (`actions/checkout`, `Swatinem/rust-cache`) to immutable 40-char commit SHAs and set `persist-credentials: false` on every checkout so `GH_TOKEN` is never persisted in `.git/config` on self-hosted runners.
   - Scoped `actions: read` down from workflow-wide to only `in-order` (`fast.yml`) and `queue` (`release.yml`), keeping top-level `permissions` at `contents: read`.
   - Guarded `queue` and `build` in `release.yml` so `workflow_dispatch` only builds `refs/heads/main` and `workflow_run` only queues `push` events from the same repository.

2. **Fail-closed release queue and push-ordering API loops (C1, M11):**
   - Fixed `ci/release-queue.sh` so `gh api` errors are captured before `sort`/`tr` instead of failing open and emitting `release=true`; dropped the 24h `created` cutoff that could miss manually re-run older jobs.
   - Validated `$repo` and numeric `$run`/`$previous` SHA arguments in `ci/release-queue.sh` and `ci/fast-wait-previous.sh`, retrying transient `gh api` failures up to `MAX_API_RETRIES = 5` before failing closed.

3. **Production guard coverage and Strix Beta / GC input safety (C2, H10, M3, M4):**
   - Tightened `NAME` / `CURRENT_NAME` validation in `ci/on-strix-beta.sh` and `ci/strix-gc.sh` to start with `[A-Za-z0-9]` and reject `.`, `..`, `-*`, and `/` before remote SSH/rsync or `rm -rf`.
   - Serialized `ci/strix-gc.sh` under `flock "$root/.gc.lock"`, eliminated unquoted word splitting over idle directories, and escaped embedded `"` in dropped PostgreSQL database identifiers (`""`).
   - Updated `ci/on-strix-beta.sh` to enforce `-o StrictHostKeyChecking=yes`, stage git bundles safely via trapped `mktemp` files, store build logs in trapped remote `mktemp` files under `~/magnus-teams-ci/`, clear `.running/<name>` in a remote signal `trap`, and skip npm lifecycle scripts with lockfile-hash validation.
   - Updated `ci/production-guard.sh` to skip wrapper prefix option values (`sudo -u`, `env -C`, `timeout -s`, `nice -n`), block `cargo install`, and block `ci/fast.sh`, `sandbox/build.sh`, `sandbox/image.sh`, `brokered/build.sh`, `release/ensure-tauri.sh`, and `ci/ratchet.sh clippy-desktop`.

4. **Atomic, verified, locked handover, publishing, and DB migration credentials (H1–H9, M1, M5–M10, M12, L2–L7):**
   - Added `--admin-url-file <path>` (preserving backward-compatible `--admin-url`) to `crates/magnus/src/cli.rs` (`migrate` and `restore`) and switched `release/to-server.sh` to `--admin-url-file` so Postgres admin credentials are never exposed in `/proc/<pid>/cmdline`.
   - Hardened `release/hand-over.sh` and `release/fetch-build.sh` with non-empty digit `RUN_ID` checks, strict 16 lowercase hex `image-hash` checks, `git rev-parse HEAD` commit verification, `SHA256SUMS` generation/verification, `flock` across all 3 sandbox image files (`vmlinux`, `rootfs.ext4`, `computer.ext4`) with `rm -rf` + `mv -T` recovery, and optional handover of Strix Beta's verified `browser/node_modules`.
   - Hardened `release/publish.sh` and `release/publish-withdrawals.sh` with per-channel `flock`, strict semver validation, `EXIT HUP INT TERM` traps, `os.fsync`, `set -f` comma parsing, and staged signing inside a temp directory before moving packages into the updates directory.
   - Fixed masked command-substitution failures (`LDAI_RUNTIME_FILE`, `signing-key.sh`, `brokered/build.sh` loops) and added locked desktop/Windows fetches and builds in `release.yml`.
   - Added `--ignore-scripts` and `.lock-sha` freshness tracking to `npm ci` calls in `ci/fast.sh`, `ci/on-strix-beta.sh`, `release.yml`, and `release/to-server.sh`; reused `MAGNUS_BROWSER_MODULES` on production deploys when available.
   - Added Stripe, Xero, and QuickBooks registration provisioning to `release/provision-registrations.sh` and `release.yml`.
   - Hardened `release/can-publish.sh` (`0600` check when `MUST=1`), `release/signing-key.sh` (`umask 077`, `--throwaway`), `ci/ensure-node.sh` (`flock`, atomic unpack, HTTPS TLS 1.2+), `ci/egress-check.sh` (tracks brace depth inside `#[cfg(test)]` modules across comments/strings and scans `brokered/` + `sandbox/`), `ci/ratchet.sh`/`ci/no-scripts.sh` (trapped temp files, `xargs -0r`), `release/ci-clean.sh` (`curl -K -` stdin auth, `mktemp`), `sandbox/build.sh` (fail closed without `vmlinux.sha256`, verify before `mv`, `--locked`), `dev/{postgres,services}.sh`, and `website/app.js` (`escapeHtml`).

## Remaining Owner / Host / Infra Follow-Ups

These items cannot be completed from the repository alone and require operator action on GitHub / `magnus-server` / Strix Beta:
1. Create a protected GitHub Environment (`production`) limited to `main` and attach `release.yml`'s `publish` job to it (and verify `0600` mode on `~/.magnus-teams-release/update.key` on `magnus-server`, optionally adding a passphrase in an Environment secret).
2. Populate GitHub Actions secrets `STRIPE_CLIENT_ID`, `STRIPE_CLIENT_SECRET`, `XERO_CLIENT_ID`, `XERO_CLIENT_SECRET`, `QUICKBOOKS_CLIENT_ID`, and `QUICKBOOKS_CLIENT_SECRET`.
3. Sync the updated `ci/production-guard.sh` hook to its installed path on `magnus-server`.
4. Provision `/usr/local/lib/magnus/bwrap` out-of-band on `magnus-server` and remove passwordless `sudo` privileges for the Actions runner account before removing the bootstrap check in `release/to-server.sh`.
5. Ensure `cargo-tauri` on `strix-build` and `magnus-teams` matches the pinned version (`release/ensure-tauri.sh`) and pin `sandbox/Dockerfile` base image/PyPI digests (`--require-hashes`) plus `.github/workflows/fast.yml`'s `pgvector` digest in an environment with Docker Hub/PyPI digest verification.
