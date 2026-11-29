# Replaced means removed, and a check holds it

The owner, 2026-11-28: "There needs to be a rule that anything that is
replaced is removed. Not updated, not appended, not mangled together because
it's easier. The fact that teams is completely gone for several dozen
versions now but teams.css is still being used is a problem."

## What went wrong

Retiring something was recorded in a decision, but nothing held the code to
that decision. Each later change was made in place, under whatever names the
code already had. So the old concept kept its files, routes and words, and
new work grew on top of them. Found on 2026-11-28 (read-only audit):

- `2026-11-27-retire-missions-from-projects` removed every Mission and
  Release Airlock surface. Yet the mission routes are still served
  (`team/mission_routes.rs`), `desktop/ui/server.js` still has their
  wrappers, the orchestrator is still there but nothing reaches it, and
  `kernel.rs` still restarts old lanes' watchers at boot.
- `2026-11-22-retire-team-agent-runs` says no team run starts. Yet sub-agent
  and compartment code still write a sub-run under a team run.
- Teams became shared projects, and shared projects became the personal chat
  with many users. Yet the app still loads `teams.css`, `teams.js` and
  `team-*.js`.

## Choice

- **The rule** (AGENTS.md, Rules): a change that replaces something deletes
  the old one in the same commit. That means its code, routes, tools,
  styles, tests, file and module names, and the words users see. It is
  never kept beside the new one, updated in place under its old name, or
  merged into it. Only an event kind's reader stays, because event kinds
  are never deleted.
- **The check**: each retired concept is listed in `ci/retired.txt` with a
  pattern, the event readers it may keep, and what replaced it.
  `ci/ratchet.sh retired` counts every line and file path that still names
  it and requires that count to equal `ci/retired-baseline`. A push that
  adds a use fails. A push that removes some must lower the baseline in the
  same commit, so the count only falls and cannot creep back to an old high.
  The fast tier runs it on every push, and `ci/ratchet-check.sh` checks that
  it fails as it should. Decisions, docs and the invariant tests are not
  counted: they are the record, or the owner's.
- **Why a count and not a ban**: the leftovers are large and woven through
  live code. A ban would block every push until they are all gone. The count
  stops them growing from today and shows how much is left. It moves only
  down, to zero.
