# 2026-11-29 — The app says "shared", not "team"

## Choice
The desktop app's code for shared projects and their conversations kept the
retired word: `teams.css`, `teams.js`, `team-*.js`, the `Team`, `TeamChat`,
`TeamCommand` and `TeamPanel` objects, `.team-*` classes, `data-team-*`
attributes, the `#/team/` route and words people read ("Share to team",
"Team computers"). The owner named exactly this on 2026-11-28 ("teams is
completely gone ... but teams.css is still being used"). It all says
"shared" now, in one change:

- files: `shared.css`, `shared.js`, `shared-chat.js`, `shared-conversation.js`,
  `shared-panel.js`, `shared-command.js`, `shared-people.js`, and their checks
  (`desktop/tests/shared-*.mjs`, `tests/scratch/tests/shared_own_view.rs`);
- objects and types: `Shared`, `SharedChat`, `SharedHome`, `sharedHref` and so
  on; classes `.shared-*`; attributes `data-shared-*`, except the file a
  co-edit opens, which is `data-coedit-file` (`data-shared-file` was taken);
- the route is `#/shared/<project>`, and the server's invite pages send the
  newcomer there. The `#/teams` list route is gone: everything that went
  there goes to `#/projects`, which lists personal and shared projects
  together. The unused `.teams-page` styles, the "Teams" page title and the
  `fit` argument for a workspace's own rail (always false) are gone too;
- words: "Post to a shared project", "Shared projects' computers", "the
  shared project or your admin allows no more than this".

What keeps the word, each read from elsewhere and renamed with the server's
`team` module, not here: the server's routes, fields and file paths the app
names (`/v1/team/notices`, `team_admins`, `crates/magnus/src/team/...`,
the spend label "Team agent · …"), and the old `team-draft:` keys an
earlier version left on a device, which the app still finds and deletes.
Checks that the old names stay away were removed, not renamed: the ratchet
holds the word down, and renamed they would look for names that never existed.

"Workspace" and "channel" are not retired and stay; whether to rename them
is the owner's open question.

## Reason
Replaced means removed (2026-11-28): the teams concept became shared
projects, so its files, names and words go. Doing the app's part in one
change keeps every file, selector and check moving together; the server's
`team` module follows as its own change.
