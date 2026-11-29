# The team-agent run code is removed

No path has started a team-agent run since 2026-11-22
(`2026-11-22-retire-team-agent-runs`), but the machinery that ran one stayed:
its run kinds, its prompt, its tool flag, its rules for what a team thread may
use and whose sign-in it acts through, and sub-agents inheriting it. A team
run an older release left suspended could still be resumed and run under all
of it. Under "replaced means removed" (2026-11-28) it goes.

## Choice

- **Old runs end at boot.** Before anything resumes a run, the server cancels
  every unfinished team run, with its sub-agents
  (`Kernel::end_old_team_runs`). Nothing else ever runs one again, so nothing
  needs to know how one runs.
- **Deleted:** `RunKind::TeamRequest` and `TeamRoutine`, `Prompt::Team`,
  `instructions/team.md` and its version, `RunKind::in_team`, `converses` and
  `offers_records` (they now said the same as `is_chat_turn`), the `in_team`
  tool flag and every use of it, the team-run branches of the admission rule
  (and the `Setting` it read for them), of `index_for`, `team_read_knowledge`,
  `app_owner` and the harness context, `workspace_apps` (what a team run was
  told of apps), `live_notes`, `NewRun.team` and the sub-agent and research
  inheritance of it, and the team agent as a subject of new work
  (`Subject::new_work`, `holds_new`, `refuse_new` lose their `team` flag).
  Background work always asks its person now: the only work that could not, a
  team routine, is gone (`background_asks`, `asks_no_one`).
- **The team agent is gone as an agent.** Admin › Agents lists each person's
  agent only; a run is always its person's agent's, and its computer is its
  person's. A switch or pause an older release recorded on the team agent
  reads as nothing, since no admin could release it now. Removing a member
  and deleting a shared project end the asks running there (a deleted
  project's asks were not ended before, only its team runs).
- **Spend is next, on its own.** The allowance still reads a team run's
  workspace and channel limits, and the money ledger still files a team
  run's spend under its workspace and channel. Neither can apply to new
  spend now; the workspace limit itself stays, since work the project pays
  for counts against it. Removing the team-run paths and the channel limits
  touches the money rules and their tests, so it is its own change.
- **The record stays.** `Change::Run` still folds into the team ledger, so old
  runs keep their workspace and channel for spend attribution, erasure and the
  history views. The test fixture `recorded_team_run` writes one as those
  releases did.
