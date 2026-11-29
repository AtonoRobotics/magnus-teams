# Old team runs need no boot step

`Kernel::end_old_team_runs` (`2026-11-28-team-run-code-removed`) cancelled
at boot every team-agent run an older release left unfinished. Production
has booted with it, so every such run in its log has ended, and no release
makes one. The step and its test are deleted.

The record of those runs stays, as `RecordedRun` (it was `TeamRun`), and the
test fixture that writes one is `recorded_run`: `Change::Run` still folds
into it for spend attribution, erasure and the history views. With that the
retired names `team_runs` and `airlock` reach zero in the code.

## Missions and lanes

- The retired-names ratchet exempts the readers of the mission events
  (`events/mission.rs`, `team/missions.rs`, `team/copies.rs` and its tests),
  as `ci/retired.txt` says event readers are: they must keep the old words.
- A co-edit proposal's two fields keep their stored names, `mission` and
  `lane`, but in Rust they are `goes_with` and `ask_task`, what they hold now.
- The tests that checked a retired feature stays gone (no `mission_id` on an
  ask, no missions route, no Missions in the project page) are deleted: the
  ratchet holds the words down. A test hotel is the Harbor View Inn.
