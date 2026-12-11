# Stage 7B: Bounded Caches, Egress CA Caching, Indexed Task Queries, Keyed Locking, and Blocking Offload

Date: 2026-12-10

## Decisions

1. **Bound remaining in-memory caches and pending maps (M2):**
   - `auto_review.rs`: enforced `MAX_CACHED` eviction of oldest entries after expiry retain in `remember_in`.
   - `computer/takeover.rs`: enforced oldest-ticket eviction at `MAX_LIVE_TICKETS` via `issue_in`.
   - `oidc.rs`: replaced TOCTOU `room()` check plus unlocked map insertion in `begin` and `start` with atomic `with_room` locking both `pending` and `code_flows` together.
   - `channels/slack/install.rs` & `verify.rs`: added `MAX_PENDING_INSTALLS = 256` (`Started::make_in`) and `MAX_REMEMBERED_EVENTS = 16_384` (`Taken::first_in`) oldest-entry eviction.
   - `channels/mod.rs`: enforced `MAX_OPEN_LINKS = 2048` in `Links::make`.
   - `admin_app/identity_provider.rs`: added `MAX_IDP_TESTS = 64` and `started` timestamp eviction in `test()`.
   - `shared/presence.rs`: bounded rooms (`MAX_PRESENCE_ROOMS = 1024`) and per-room people (`MAX_PRESENCE_PEOPLE_PER_ROOM = 1024`) with empty-room cleanup via `prune_and_insert`.
   - `computer/egress/download.rs`: bounded `Redirects` to `MAX_REDIRECT_COMPUTERS = 512` by oldest timestamp and cleared in-memory redirect history in `Carried::forget`.

2. **Cache egress CAs per computer, keep leaf LRU eviction, and prune closed pages (M3):**
   - `computer/egress/ca.rs` & `mod.rs`: replaced whole-cache clearing on overflow with LRU oldest-entry eviction (`insert_leaf_lru`), added a per-computer `CachedCa` cache (`MAX_CACHED_CAS = 256`) guarded by explicit `!vault.is_sealed()` verification so sealing revokes cached issuance, and offloaded TLS leaf generation via `server_config_async` on `spawn_blocking`.
   - `computer/egress/http.rs`: bounded `page_assets` with `MAX_TRACKED_PAGES = 1024` and `prune_closed_pages` (reading `kernel.read` before taking `learned`/`page_assets` locks to avoid lock inversions), and switched CONNECT TLS config generation to `server_config_async`.

3. **Maintain secondary indexes for sub-agent, inbox, and schedule queries (M4):**
   - `sub_agents.rs`: added `by_parent: HashMap<String, Vec<String>>` maintained across `apply` and `Forget::forget` so `room()`, `below()`, and `active_below_count()` avoid full-ledger scans.
   - `state/inbox.rs`: added `open_by_run: HashMap<String, BTreeSet<String>>` (excluded from `canonical_fields()`) maintained across inbox item lifecycle mutations and `Forget::forget`, making `open_for_run()` O(|run items|) instead of O(|all items|).
   - `api/work.rs`, `api/schedules.rs`, and `controls.rs`: pre-grouped `s.tasks` once per listing instead of scanning all tasks per schedule or root run.

4. **Narrow `Kernel::decide` serialization and split run cancellation commits (M6):**
   - Replaced global `Kernel::decide: tokio::sync::Mutex<()>` with keyed `DecideLocks` (`MAX_DECIDE_LOCKS = 512` idle-pruning threshold) in `kernel/types.rs` and `kernel.rs`.
   - Split `cancel_trees` / `cancel_tree` in `run_end.rs` into `cancel_trees_commit` / `cancel_tree_commit` plus `stop_cancelled`, allowing all 14 `decide` callers (`inbox`, `takeover`, `identity`, `unattended`, `work`, `payments`, `chat`, `settings`, `sign_in`, `spend/requests`, and `a2a/inbound`) to serialize on fine-grained keys (`person:*`, `card:*`, `subject:*`, `spend:*`, `workspace:*`, `a2a:*`) and drop the lock before running async teardown, wakes, and edit observations.

5. **Eliminate global launch and tool-screening serialization stalls (M7):**
   - `adapters.rs`: added bounded per-adapter `starting` locks (`MAX_ADAPTER_START_LOCKS = 64`), releasing `running`/`configs` locks while launching a process and serializing `install()` against concurrent starts.
   - `tool_gate.rs`: replaced the process-global `SCREENING` mutex with a bounded per-`(tool, hash)` `screening_lock` map (`MAX_SCREENING_LOCKS = 512`).

6. **Offload blocking CPU and filesystem work off Tokio async worker threads (M8):**
   - `attachment_hold.rs`: moved base64 decoding and SHA-256 hashing before acquiring `HELD`, calling `prune` after inserting the batch.
   - `backup.rs`: offloaded backup serialization/sealing/writing, read-back verification, retention pruning, `mirror` directory counts, and `restore` key/file read/decrypt/erasure filtering via `spawn_blocking`.
   - `computer/export.rs`: offloaded manifest JSON serialization and tar packing to `spawn_blocking`.
   - `update.rs`: offloaded release read, signature verification, unpacking, and `VERSION`/binary checks in `prepare` to `spawn_blocking`.
   - `sandbox.rs`: offloaded disk setup, `mkfs.ext4`, config write, and Firecracker spawn in `launch_in` to `spawn_blocking`, and switched `console.log` reads, `cp`, directory creation, and teardown removals to `tokio::fs` and `tokio::process::Command`.
   - `artifact/exports.rs` & `routes.rs`: offloaded base64 decode, `drawn`, `Body::of_parts`, `ooxml::docx`, and `ooxml::xlsx` generation to `spawn_blocking`.
   - `ui/apps.rs`: switched stored view reads in `view` to `tokio::fs::read`.

7. **Per-run memory cleanup, per-person waiting-frame bounds, and panic-safe push sweeps (L1–L3):**
   - `run_end.rs`: cleared `approved_edits`, `handle_reservations`, and `live_text` state for each run ended in `end_run`.
   - `ui/frames.rs`: added `MAX_WAITING_FRAMES_PER_PERSON = 16` eviction and `Caller` extractor authentication in `make` so one user cannot evict another user's pending frames.
   - `push_subs/mod.rs` & `kernel.rs`: replaced process-global `static LAST/RUNNING` with per-Kernel `PushSubsGate` and RAII `RunningGuard` so concurrent sweeps remain blocked without bumping `last` on rejection and panics cleanly release the running flag.
