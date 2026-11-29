# 2026-11-29 — The one who shares a project owns it, and there is no admin

## Choice
The owner, 2026-11-29: "Project owner is the one who shares it. No admin.
Owner can assign project owner to another user if they leave it."

- A shared project's roles are owner, member and guest
  (`shared/role.rs`). The person who shares it owns it. What an admin
  did there, the owner does: remove someone else, delete what others
  posted or added, set the ceiling, read the audit, open apps and sign the
  project in to them, untie a conversation from a project, add an outside
  agent, delete the project. Anyone in it still adds people.
- The owner leaves by handing the project on. Making a member the owner
  (`POST /v1/workspaces/{ws}/members` with `"owner"`) makes the old owner a
  member in the same step, so a project keeps one owner. Only the owner
  hands it on, and only to a member, not a guest or someone outside it. No
  invite link makes anyone the owner. In the app, the owner's Leave asks
  "Who owns … after you?" among its members, then leaves. With only
  guests or nobody else, the owner deletes the project instead.
- The app says Owner, not Creator, since ownership can now move. The Apps
  card's choices are "Not here", "Everyone but guests" and "Only me".
- The server's Team Admin role is gone: `shared/team_admin.rs`, the
  start-up seeding, the `team-admin` provider role, the admin route
  `PUT /v1/admin/people/{id}/team-admin`, and the `team_admin` flag on the
  admin session. It gated nothing since 2026-11-22, when anyone could
  start a shared project. The admin list of shared projects now sends
  names and counts only, as the app already showed.
- The Terms of Use, the Privacy notice and the Tester Terms say "shared
  project" and name its owner where they named a team workspace and its
  Team Admin. Their dates are now 2026-11-29, so people accept the new
  version once.

## Older records
An event kind is never edited. `team_admin` and `team_admins_seeded`
events are read and change nothing. An "admin" an older release recorded
is read in the narrower sense, so nobody gains a right from it:
- a person who was an admin is a member;
- an app opened to admins is open to the owner alone, in a recorded grant
  and in an older app's request (`connector_roles`);
- an invite link carrying "admin" admits a member.

Projects with more than one owner from before keep them. Any of them may
leave while another stays.

## Why
The owner's words settle it. A second tier inside a project added rules
and settings without adding work people do, and the 5–50 person
companies Magnus is for do not need it. The legal text named a role that
no longer exists, and accurate terms matter more than avoiding one
re-acceptance.

## Check
- `shared::role::tests::an_older_admin_reads_as_the_narrower_role`
- `shared::membership_tests::a_shared_project_keeps_one_owner_and_nobody_reaches_above_their_role`
  and `the_owner_removes_anyone_leaves_and_the_owner_hands_it_on_to_go`
- `admin_app::workspaces_tests` (no member names, no team-admin route)
- `desktop/tests/shared-members-check.mjs` (hand on and leave) and
  `shared-apps-check.mjs` ("Only me", no admin choice)
