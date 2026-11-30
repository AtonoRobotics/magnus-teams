# Retire Shared Workspace Routines in Favour of Personal Schedules + `shared_report`

## Choice

1. Applied `2026-11-29-inv8-drops-shared-routines.patch` to `tests/invariants/tests/inv8_team.rs` (dropping Test 40 for `/v1/workspaces/{ws}/routines`).
2. Removed `crates/magnus/src/shared/{routines.rs, routine_sweep.rs, routine_tests.rs}`, the `/v1/workspaces/{ws}/routines` HTTP routes, `Workspace::routines`, and `Held::routines` in `admin_app/remove.rs`.
3. Moved `shared::schedule` (boot-time `resume_answer_watchers` and 60-second `follow_up_quiet_threads` sweep) into `crates/magnus/src/shared/conversation.rs`, and kept `Change::Routine*` variants + `Routine` in `crates/magnus/src/shared/change.rs` as append-only serde readers that replay as safe no-ops.

## Reason

Recurring reports into a shared project now run on each collaborator's own personal Magnus schedule and post scrubbed summaries via the boundary-checked `shared_report` builtin (Phase 4), eliminating a duplicate scheduler, route tree, and person-removal transfer path.
