# Stage 1: Tiered ModelRouter, Native Gemini Adapter, SSRF URL Guard, Hot-Path Triage, and Conflict-Aware Scheduler

Date: 2026-12-11

## Decisions

1. **Tiered `[model]` configuration and `ModelRouter` circuit breaker:**
   - Extracted `crates/magnus/src/config/model.rs` (`Model`, `ModelRef`, `ModelTier`) adding explicit `fast`, `nano`, and `local` tiers while retaining `worker` as a backwards-compatible fallback alias for `fast`. All tier references are validated on `Config::load`.
   - Added `crates/magnus/src/run/router.rs` (`ModelRouter`, `TaskClass`, `RouteTarget`) mapping internal workload classes (`AutoReasoning`, `AmbientTriage`, `MemoryPass`, `EnvelopeExtract`, `SubAgent`, `KnowledgeExtract`, `SpokenScript`) onto configured `nano`/`fast`/`local` tiers with per-endpoint circuit breaking (`CIRCUIT_FAILURE_THRESHOLD = 3` consecutive `Unavailable`/`UsageLimit` failures, `CIRCUIT_OPEN_SECS = 60s`, bounded `MAX_CIRCUIT_ENTRIES = 64`).
   - Preserved safety isolation strictly: when `[safety] reviewer_model` or `monitor_model` is configured, `TaskClass::AutoReview` stays pinned unconditionally and never downgrades to the working model or weaker tiers.

2. **Native `crates/adapter-gemini` implementing `magnus.adapter/1`:**
   - Added `crates/adapter-gemini` speaking Gemini `streamGenerateContent?alt=sse` and `/models` directly over `magnus_adapter_proto` without proxying through `adapter-openai`.
   - Implements full streaming UTF-8 SSE parsing (`SseFrames`), `functionCall`/`functionResponse` mapping with thought-part/signature round-tripping, `cachedContentTokenCount` tracking, schema sanitization, thinking budget mapping, fail-closed pricing (`unpriced` refusal when `prices` omits a model), API-key header precedence, model ID path-traversal checks, and allowlist registration in `crates/magnus/src/adapters.rs` and `ci/egress-check.sh`.

3. **Shared SSRF URL guard across config, owner API, and all three native model adapters:**
   - Added `crates/adapter-proto/src/url_guard.rs` (`validate_provider_url`, `validate_adapter_settings`) blocking non-HTTP(S) schemes, URL credentials/fragments, public cleartext `http://`, IPv4/IPv6 cloud metadata (`169.254.0.0/16`, `fe80::/10`, `fd00:ec2::/32`, `metadata.google.internal`, `100.100.100.200`), transition/multicast ranges, and gating RFC1918/CGNAT/ULA/internal domains and loopback.
   - Enforced `url_guard` at `Config::load`, `PUT /v1/adapters/{id}` (ignoring caller `allow_private_network` overrides via `honor_setting_private = false`), and at request time inside `adapter-anthropic`, `adapter-openai`, and `adapter-gemini`.

4. **Hot-path latency optimizations:**
   - `run/auto_reasoning.rs`: Added `fast_obvious_level` deterministic short-circuit for unmistakable single-turn greetings/acks and tightened `CHOICE_TIMEOUT_SECS` to `6s`.
   - `auto_review.rs`: Added `compact_value` (`16 KiB` field cap, max depth `12`) so huge blobs do not inflate Auto Review prompts.
   - `ambient_watch.rs` & `proactive.rs`: Added 2-stage `triage_watched_diff_async` combining zero-cost Stage A rules with an optional zero-tool quarantined `nano`/`fast` LLM classifier (`#[serde(deny_unknown_fields)]`) that fails safe back to Stage A.

5. **Conflict-aware parallel tool scheduler (`run/scheduler.rs`):**
   - Extracted `resource_key` in `boundary.rs` and added `crates/magnus/src/run/scheduler.rs` (`BatchKind`, `ConflictKey`, `plan_batch`, `admit_parallel_actions`).
   - Allows disjoint reads and disjoint reversible connector writes across distinct resources/apps to run concurrently while keeping reads and writes strictly separated across taint boundaries so read-derived `untrusted`/`private` taint folds before writes enter `policy_stage`, serializing same-resource/keyless-same-app writes and `Exclusive` tools (`computer_*`, `browser_*`, `sandbox_*`, `local_*`, records, irreversible/financial), and capping parallel concurrency atomically under `spend_holds.reserve` + `spend::tree::actions_left`.

## Verification Summary
- `cargo fmt --all --check`: passed.
- `cargo fetch --locked --offline`: passed.
- `cargo test --locked -p magnus-adapter-proto -p magnus-adapter-gemini -p magnus-adapter-openai -p magnus-adapter-anthropic`: 42 passed, 0 failed (`7 + 5 + 22 + 8`).
- `cargo test --locked --workspace --lib --bins` (against local Postgres): `magnus` 1,612 passed (+ `many_records_merge_in_linear_time` re-run passed; 1 ignored snapshot printer) plus all brokered, local, guest, computerd, adapter, and scratch unit tests passing after updating `tests/scratch/src/ci_scripts.rs` for `--locked` in `ci/acceptance.sh`.
- `sh ci/ratchet.sh clippy`: 2 warnings (at baseline 2).
- `sh ci/ratchet.sh size`, `retired`, `tokens`, `ci/no-scripts.sh`, and all `ci/*-check.sh` scripts: passed.
