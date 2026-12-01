# Invariant scripts say where the work stands, as a run does

**Choice.** The scripted model in six invariant tests calls `work_status`
done before `task_complete`, through a new helper `work_done()` in
`tests/invariants/src/lib.rs`. The tests are:
- `inv3_event_log`: `crash_after_a_side_effect_does_not_repeat_it` and
  `all_state_is_rebuilt_from_the_event_log_and_its_content`;
- `inv4_taint`: `a_blocked_message_goes_out_only_revised_and_reviewed_again`;
- `inv5_model_decides`: `every_app_call_traces_to_a_model_decision`;
- `inv7_verify`: the four scripts that end with `fail("unexpected turn")`.

Nothing they assert changes. The owner approved the change on 2026-11-30
and it is applied in the same commit as this note's update.

**Reason.** Since 2026-11-29 (open-work-and-approved-plans), a run that
changed something says where its work stands before it ends. "If it ends
without saying, the kernel gives it one more step and tells it why." The
scratch tests were updated for that step. The invariant scripts could not
be, so each run that changed an app spent its scripted `task_complete` on
that ask, and its next step was "script exhausted" (status `failed`) or the
`fail("unexpected turn")` guard. These tests have failed since the open-work
change, and the blocked-message test failed for this reason alone: the
revised message was reviewed, allowed and sent, as it should be.

The kernel stays as decided. The extra step is the open-work design, so
the scripts follow the run rather than the run bending to old scripts.
