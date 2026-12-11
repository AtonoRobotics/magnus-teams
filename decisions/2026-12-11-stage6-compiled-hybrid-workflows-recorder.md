# Stage 6: Compiled Hybrid Workflows, Crash-Resumable Runtime, Opt-In Takeover Recorder, and Flagship Catalog Routines

## Context

Stages 1–5 hardened Magnus's model router and cost triage, policy boundary, personal remote MCP/OpenAPI integrations, semantic memory/entity graph, and semantic desktop control (`AT-SPI2`/CDP with pooled virtual Xvfb displays). Routine execution remained prompt-driven end-to-end: repeatable data pipelines spent LLM tokens on mechanical filtering/sorting/aggregation, could not resume deterministically mid-run after a host restart without re-invoking tools, and lacked a safe way to convert owner computer demonstrations into structured routines without risking credential leakage.

Stage 6 introduces a compiled hybrid workflow intermediate representation (`WorkflowSpec`), a crash-resumable DAG runtime anchored on `Kernel::execute`, opt-in redacted takeover-to-routine recording, and deterministic workflow definitions for six flagship catalog routines.

## Choices

1. **Typed `WorkflowSpec` DAG IR & deterministic transform/expression engine (`crates/magnus/src/workflow/ir.rs`, `expr.rs`, `mod.rs`)**
   - Defined `WorkflowSpec`, `WorkflowStep`, `StepKind` (`Tool`, `Transform`, `ForEach`, `Llm`, `Gate`, `Complete`), `LoopAction`, `TransformOp` (`AgingBuckets`, `Filter`, `Sort`, `Limit`, `Pick`, `Count`, `Flatten`, `Merge`, `Template`), and typed `Condition` ASTs with compile-time validation (bounds limits, reference validation for `inputs.*`/`steps.*`/`item.*`, cycle detection, and topological ordering).
   - Pure transforms and conditions execute deterministically in Rust without invoking an LLM, keeping zero-LLM pipelines deterministic and cost-free.
   - `StepKind::Llm` wraps resolved prompt inputs in `<untrusted_data>` tags, resolves targets via the Stage 1 `ModelRouter` with `Kernel::paid_call` ledger accounting, and validates strict JSON output when `output_schema` is declared.

2. **Crash-resumable `Ev::Workflow` event ledger & boundary-enforced runtime (`crates/magnus/src/workflow/ledger.rs`, `runtime.rs`, `events.rs`, `state.rs`, `forget.rs`, `run/agent_loop.rs`)**
   - Recorded every workflow definition, run, and step checkpoint (`RunCreated`, `StepStarted`, `StepCompleted`, `StepFailed`, `StepSuspended`, `Completed`, `Failed`, `Cancelled`) via `Ev::Workflow` into `State::workflows` with matching stripping tests (`events_content.rs`, `events_content_test.rs`) and full PII/content removal in `Forget` (`forget.rs`).
   - Routed every `Tool` and `ForEach` tool call strictly through `Kernel::execute` (the K3 policy/approval/egress boundary), supporting connector alternative selection, bounded backoff retries on transient errors, approval-edited input reuse, and fail-fast propagation on inbox declines or kill-switch activation (`stop_if_halted_or_ended`).
   - Integrated `Kernel::wake` recovery (`drive_workflow`) so server restarts skip completed steps and completed loop indices using persisted ledger checkpoints without re-executing external side effects.

3. **Async stack frame boxing on Tokio worker threads (`crates/magnus/src/boundary.rs`, `workflow/runtime.rs`, `workflow/expr.rs`)**
   - Stack profiling under `gdb` showed unoptimized debug frames of `883 KB` in `Kernel::execute` and `528 KB` in `Kernel::pipeline` (`1.41 MB` combined) on 2 MiB `tokio-rt-worker` threads prior to invoking `cedar_policy` (`~108 KB`), causing a deterministic worker stack overflow (`SIGABRT`) when workflows invoked `Kernel::execute`.
   - Boxed the deep async boundary stages (`pipeline`, `policy_stage`, `person_rules`, `settle`, `call`, `finish`) in `crates/magnus/src/boundary.rs` and workflow recursion/tool/LLM sub-futures in `crates/magnus/src/workflow/runtime.rs` with `Box::pin(...)` instead of enlarging Tokio worker stacks or weakening boundary checks.
   - Added private `StepExec<'a>` in `workflow/runtime.rs` and elided the explicit `'a` lifetime on `walk_dot` in `workflow/expr.rs` to satisfy Clippy without warning suppressions.

4. **First-class `workflow_gate` inbox waits (`crates/magnus/src/state/inbox.rs`, `inbox.rs`)**
   - Added `"workflow_gate"` to `WAITS_OF_A_RUN` and atomic resolution handlers (`allow`/`approve` vs `reject`) in `Kernel::respond`, enabling declarative human-in-the-loop approval gates (with optional conditions) that suspend and resume workflow runs through the existing inbox model.

5. **Opt-in takeover-to-routine recorder (`crates/magnus/src/workflow/recorder.rs`, `computer/{mod.rs, semantic_redact.rs, takeover.rs}`)**
   - Kept recording strictly opt-in behind owner-verified start/step/stop endpoints, bounded by `MAX_RECORDED_ACTIONS` and `RECORDING_IDLE_TIMEOUT_SECS`, dropping noisy `focus` events and coalescing consecutive `set_value`/`type` edits.
   - Reused `computer::semantic_redact` (`is_sensitive_input`, `contains_secret_otp_digits`) so passwords, OTP codes, and secret tokens are redacted immediately before entering session buffers and compiled into mandatory `Gate { require_approval: true }` steps in the generated `WorkflowSpec`.
   - Wired `Takeover::hand_back` to abort any active recording on that computer via `self.workflow_recorder.abort_computer(id)`.

6. **Owner-isolated workflow API, schedule bindings, and flagship catalog routines (`crates/magnus/src/workflow/routes.rs`, `api.rs`, `api/schedules.rs`, `schedule_sweep.rs`, `routines.rs`, `catalog/routines/*.toml`)**
   - Added owner-isolated routes (`/v1/workflows`, `/v1/workflows/compile`, `/v1/workflows/{id}`, `/v1/workflows/{id}/run`, `/v1/workflows/runs/{run_id}`, `/v1/routines/{id}/run`, `/v1/computers/{id}/takeover/recording/{start,step,stop}`) and `ScheduleBound`/`RunBound` workflow execution support in scheduled runs.
   - Added optional `workflow` (`WorkflowSpec`/`WorkflowSummary`) to catalog routines in `crates/magnus/src/routines.rs`, keeping the existing `Entry` JSON wire shape unchanged when `workflow` is absent, and compiled six flagship routines (`morning-brief.toml`, `pr-review-queue.toml`, `overdue-invoices.toml`, `monday-ar-summary.toml`, `payment-matching.toml`, `invoice-po-match.toml`) using verified `catalog/*.toml` tool names.

## Consequences & Verification

- **Positive:** Repeatable multi-step business routines run deterministically with reduced or zero LLM calls, survive server restarts cleanly, preserve K3 boundary and inbox guarantees, and enable safe demonstration-to-routine capture without storing plaintext passwords or OTP secrets.
- **Verification observed:**
  - `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -j 1 -p magnus --lib -- workflow:: routines:: events::content_test events::replay_test forget_tests schedule_sweep_tests` (after final `expr.rs`/`runtime.rs` cleanup): `33 passed; 0 failed; 0 ignored` (0 compiler warnings).
  - Prior full `magnus --lib` run under `--test-threads=8`: `1,644 passed, 1 failed` (`shared::coedit::records::tests::many_records_merge_in_linear_time` contention timing at `10.33s`), `1 ignored`; isolated `--exact` re-run of `shared::coedit::records::tests::many_records_merge_in_linear_time` passed in `3.84s` and `shared::forget_tests::erasing_a_person_deletes_their_shared_messages_and_leaves_everyone_elses` passed in `1.90s`.
  - `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -j 1 --workspace --exclude magnus --lib --bins`: exit `0` across all remaining workspace crates (`magnus-invariants`, `magnus-local` 33/33, `magnus-local-proto` 3/3, `magnus-microsoft-365` 2/2, `magnus-quickbooks` 1/1, `magnus-scratch` 10/10, `magnus-shopify` 13/13, `magnus-slack` 5/5, `magnus-stripe` 1/1, `magnus-xero` 1/1, `magnus-guest`).
  - `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 cargo check --locked --tests --workspace`: exit `0`.
  - `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 sh ci/ratchet.sh clippy` (after `expr.rs`/`runtime.rs` cleanup): exit `0`, `clippy warnings: 2 (baseline 2, ci/clippy-baseline)` (both baseline warnings in untouched `tests/invariants/tests/inv4_compartments.rs:151-152`).
  - `cargo fmt --all --check`, `sh ci/ratchet.sh size`, `sh ci/ratchet.sh retired`, `sh ci/ratchet.sh tokens` (`always_tools_bytes: 38945`, `chat_prompt_bytes: 5946` vs baseline `6008`, `agent_prompt_bytes: 4434`), `sh ci/no-scripts.sh`, all `ci/*-check.sh`, all `desktop/tests/*-check.mjs`, and protected-path diff check (`tests/invariants`, `.claude`, `Cargo.lock`): all exited `0`.
