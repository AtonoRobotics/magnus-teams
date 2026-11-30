# 2026-11-29 — The card checks follow the app as it is now

## Choice
Three browser-driven scratch tests (`live_cards`, `looks`,
`workspace_review`) failed on main, and so did three tests in
`connect_consent`. Each failure came from a check that was older than a
change made on purpose. Every check now follows the change and keeps
testing the same promise. No app fault was found. One `connect_consent`
test,
`a_changed_description_is_screened_and_only_a_failed_screen_holds_the_tool`,
still fails at its third look, as it did before. That is a separate
question and is not answered here.

- **Nova's rail lists no conversations.** A check opens the full sidebar
  with Conversations before it picks a conversation or counts a project's
  chats (2026-11-21 rail). A project's chats are counted under the project's
  own toggle, and must not show again in Recents. Each project's head row is
  also an `a.conv`, so the old count was wrong.
- **A task's Stop is on its stage tile.** In Nova the thread's task rows are
  its history, with no actions, and the live task's tile on the stage
  carries Stop (2026-11-24 side and bottom bento). Since 2026-11-12 the
  label is Stop, not Cancel.
- **Delete removes a schedule; Stop keeps it ended** (2026-11-23 owner
  ruling). The schedule card's check presses Delete.
- **Settings is a dialog**, and its sections are buttons in its nav
  (2026-11-20 unified Settings). Backups are under Admin > Operations, which
  says when they are "on this server's disk only". Sign out is under
  Account & Privacy. Files is the panel's tab at `#/files`.
- **An app's card is a decision in Approvals**, and the check presses Keep
  there. Settings > Connectors no longer shows it.
- **The references' look is Classic.** The looks check compared the
  default look with Antigravity's values. The default became Nova, which
  draws its surfaces over its canvas, so every surface failed. Antigravity
  is now an alias for Classic (2026-11-27 consolidation). The check now
  chooses Classic and compares it with Classic's palette, whose dark values
  are the ones 2026-11-17 set. Nova is checked against its own mockup by
  `nova-screens.mjs`. The check's measuring loop also stops waiting for
  parts that no longer exist and were never compared (`a.needs`,
  `.seg.layers` and others), which cost 60 seconds a look.
- **The kernel reuses an app's tool list for 30 seconds**
  (`LIVE_TOOLS_FRESH`, since Wave C). Tests that change an app's tools wait
  `magnus_scratch::PAST_APP_TOOLS_MEMORY` (31 seconds), one constant, not
  the 3 seconds that the old 2-second memory needed.
- **The turn that returns a task's outcome is not the person's.** It
  carries their words only inside the conversation so far (2026-11-09).
  The looks script started the trip again on that turn. When the second
  copy was the one found, it ran as the supplier search, waited for
  approval, and the test timed out. The script now acts only when the
  person's words are a block of the prompt.

## Reason
A check that fails for stale wording hides any real fault behind it, and
people stop reading it. Following each change to its decision keeps every
promise checked where it now lives.
