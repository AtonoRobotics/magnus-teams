# 2026-11-29 — Conversations are not archived

## Choice
A conversation in a shared project is no longer put away for one person.
`POST /v1/workspaces/{ws}/channels/{channel}/archive` is gone, along with
the `archived` flag in a shared project's home, the state it was read from,
the app's `channels.archive` call, and the filters that hid an archived
conversation from the rail, Recents, Projects and the command bar.

An `archived` chat event older releases recorded is still read, and changes
nothing (an event kind is never deleted). So a conversation someone put
away before now comes back onto their list.

Deleting a direct conversation from one's own list (`clear`) stays as it
was.

## Why
The app last offered Archive in the shared conversation header before
2026-11-23 (`46d0dd82` cut it with the rest of the Slack-style header
chrome). Since then the server kept the route and the app kept hiding what
someone had archived, with no way to see it or bring it back. The spec
says nothing about archiving. Replaced means removed, and a hidden chat
with no way back is worse than one on the list.

## Check
`own_view_tests::a_conversation_put_away_before_is_on_the_list` and
`desktop/tests/shared-own-check.mjs` both fail without this change.
