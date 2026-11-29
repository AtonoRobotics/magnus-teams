# Dead team-run views go, and three retired names leave the code

Four live views still read team-agent runs only while one was unfinished.
Since old runs end at boot (`2026-11-28-team-run-code-removed`) they always
answered nothing:

- a thread's working notes (`GET …/channels/{channel}/notes`, no screen
  called it);
- a channel's `working` list, shown as "X is working…" beside who is typing;
- the activity view's `asks` ("Waiting on you"), which listed suspended team
  runs; a person's own waiting work is in their inbox;
- the project panel's `work`, with its scratch suite `team_panel_live`.

They are removed, server and app. What reads old runs as history stays: the
workspace audit, the channel's past answers and work cards, and the expiry
of an old run's working notes, which still takes their content out of the
log and the backups.

Three retired names that still named live code are gone:

- `team::promote` is `team::project_share` (it shares a project in place),
  and the button class `.shared-promote-btn` is `.share-people-btn`;
- "Airlock" was the missions-era name for where held work waits; it is the
  person's inbox, in every comment and test name;
- "orchestrations" in the trash ledger's notes.

`events/mission.rs` keeps its one mention of the Airlock: it reads the
retired mission events, which are never edited.
