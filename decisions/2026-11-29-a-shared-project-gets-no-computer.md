# 2026-11-29 — A shared project gets no computer

## Choice
The server no longer makes a computer for a shared project. The look that
runs at start and every minute (`reconcile_computers`) gave every workspace
one, though the shared project's computer was retired on 2026-11-22
(2026-11-22-pure-peer-collaboration-personal-agents) and no run has used one
since: each member's own Magnus works on that member's computer. Creating
a project made none, so invariant 41 held only until the next minute.

`computer_for` finds a workspace's computer that an older release made and
never makes one. `POST /v1/computers` gives the caller their own computer
and no longer takes a `workspace`. A deleted workspace's computer is still
deleted by the look.

The computers older releases made for shared projects are deleted: the
owner said so on 2026-11-29 ("Yes, delete them"). The look deletes each,
with its files, by the usual deletion, and the app no longer lists them.

## Reason
Replaced means removed, and the invariant says a shared project has no
computer of its own. A computer per project costs the server a VM's disk
and its upkeep for nothing that runs. Deleting the existing ones deletes
whatever members left on them, so the owner decided it.

## Then: invariant 8 no longer posts a mission
`personal_context_and_credentials_never_serve_a_team_thread` ended by
posting to `rooms/{channel}/missions`, a route retired on 2026-11-27, so it
failed on main. That part tested removed behaviour and is dropped
(`2026-11-29-inv8-drops-the-mission-check.patch`); the rest of the test,
that Alice's memory, notes, files, vault and connectors never reach Bob's
run, is unchanged. All nine inv8 tests pass on Strix Beta.

## Then: the old computers go, and what served them
The look deletes every computer a shared project owns, not only a deleted
workspace's, so a workspace's deletion no longer deletes its own. Nobody
may open, control or stop one any more (`may_open`, `may_control`), the
developer view hides it, the Computers page lists only the person's own,
and a shared project's home and project panel no longer name a computer
(`shared_computer` is gone). The tests that took control of a shared
project's computer or read its files are gone with it; one test checks
the look deletes an old one and makes none. `Owner::Workspace` stays, as
stored computer events name it.
