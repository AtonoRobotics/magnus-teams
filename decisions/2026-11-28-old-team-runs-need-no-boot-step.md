# Old team runs need no boot step

`Kernel::end_old_team_runs` (`2026-11-28-team-run-code-removed`) cancelled
at boot every team-agent run an older release left unfinished. Production
has booted with it, so every such run in its log has ended, and no release
makes one. The step and its test are deleted.

The record of those runs stays, as `RecordedRun` (it was `TeamRun`), and the
test fixture that writes one is `recorded_run`: `Change::Run` still folds
into it for spend attribution, erasure and the history views. With that the
retired names `team_runs` and `airlock` reach zero in the code.
