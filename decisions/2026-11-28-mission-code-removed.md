# The mission, lane and orchestrator code is removed

Missions were retired from projects on 2026-11-27, but the code stayed:
the mission routes were still served, the orchestrator was still built,
the lane watcher still restarted old lanes at boot, and the live answer
check lived in `lane_release.rs` beside its dead auto-release half. Under
"replaced means removed" (2026-11-28) all of it goes.

## Choice

- **Deleted:** `team/mission_routes.rs`, `team/orchestrator.rs`,
  `team/lanes.rs`, `team/lane_release.rs` and their tests. The boot no
  longer resumes lanes. No lane can still be working: none has started
  since 2026-11-27, and a lane's watcher gave up after 15 minutes.
- **Moved, not kept beside:** the check every answer passes before it
  leaves its person by itself (the scrubber, the run's taint, the outgoing
  classifier, Auto Review) is `team/post_check.rs`. A shared chat's answer
  is judged as `shared_chat_answer`, no longer `team_lane_release`. Its
  tests now drive a shared chat's ask (`post_check_tests.rs`), since that
  is the path that is live. The one route still used, a project's
  members' apps, went to `team/profiles.rs`. Setting an avatar went too:
  its only caller was the side panel's People tab, which nothing opened
  (removed with the dead team views, the same day).
- **The reader stays:** `team/missions.rs` now only reads the old
  `team_mission` events. Event kinds are never deleted, and the old events
  still matter for three things: whose words each one holds, so erasing a
  person reaches them; the workspace they go with; and two profile choices
  recorded under this kind in older releases (the avatar, and apps
  hidden). Every view, release, steer and standing-release path is gone.
- **Co-editing speaks of the ask:** an agent's edit waits with a shared
  chat ask's answer (`Coedits::of_ask`, `coedit_land_ask`). The proposal
  event keeps the two field names lanes wrote (`mission`, `lane`), since
  event fields are not renamed. A new edit writes `mission: "ask"` and
  `lane: <task>`.
- **The invariant test** `inv8_team.rs` still posts to the mission routes
  in its last block. That block tests behaviour that no longer exists, and
  only the owner may edit the invariants, so the patch removing it goes to
  the owner.
