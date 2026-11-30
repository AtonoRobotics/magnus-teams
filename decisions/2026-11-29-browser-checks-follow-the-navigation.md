# The browser checks follow the navigation as it is

Scratch tests that drive the app in a browser had failed since before
2026-11-29 (desktop_flow's two, kill_switch's, task_volume, workspace_layout's
four, library's upload check, and workspace_continuity). Most waited for a
control that had moved on purpose; seven found real faults, fixed in the app
with their own commits: a Settings tab chosen again drew blank; the open
sidebar's collapse showed on Nova's compact rail; Classic's composer pushed
its send button out of its box; a Files row offered two Download buttons of
one name; on a touch screen, sidebar and panel controls were smaller than
44px; opening or closing a Nova panel sent the focus to a hidden heading;
a late image above the reader moved what they were reading, because Nova's
history redraw took the grown message as their anchor. The checks now go where the app sends a person, and keep
checking the same promise:

- **Admin is a group of Settings' tabs** (2026-11-20 unified Settings,
  2026-11-26-admin-lives-in-settings). `#/admin` opens Settings; a check
  clicks the section's tab ("Models & Providers", "Overview", "Connectors")
  in the Settings navigation, reads the section inside the dialog, and
  closes Settings before using the app behind it.
- **The kill switch is in the top bar** (`[data-admin-kill-top]`, Nova's
  frame bar or Classic's workspace bar), behind its Emergency Stop menu
  (2026-11-16-stop-button-and-sidebar-kill-switch,
  2026-11-27-tier1-ux-trust-fixes). The panel's copy shows only while a
  panel is open, and panels open only on demand.
- **Activity, Tasks, Routines and Files are the panel's tabs**
  (2026-11-26-nova-chat-and-panel-as-the-mockup,
  2026-11-28-chat-first-navigation). Nothing in the navigation is named
  Activity, and the "Activity views" links are no longer drawn. A check opens
  the panel with Approvals at the navigation's foot and picks the tab.
- **A project's home is a page** (2026-11-28-chat-first-navigation): the
  library check makes the project on Projects, gives it instructions on its
  page, uploads there, and asks through its composer, which sends.
- **Nova's panel head is the canvas's top** (`.artifact-top`); Classic's is
  `.detail-head`. The checks read either.
- **A finished task wears no status chip** (cd566648, 2026-11-16: done is
  the quiet default). The checks see it finished in its conversation card
  and in a panel that no longer says it is working.
- **The model menu is behind the composer's chip** in compact Nova
  (nova-compact.js); a check waits for the Model choice to exist.
- **The composer is a combobox** (003785db): it offers commands and
  context as you type, so a check finds it by that role, named Message.
- **The flow's scripted task follows the run as it is now**: no task
  contract (spec rev 147), and it says where its work stands with
  `work_status` before it completes (2026-11-29-open-work-and-approved-plans).
- **Nova's sidebar docks beside the stage** (2026-11-26-nova-has-one-top-bar);
  the rail check follows it there instead of a slide-out.
- **Classic's columns glide** when motion is on; the layout check reads
  widths at rest, with motion off, and takes the navigation's widths from
  `Theme.LAYOUT_BOUNDS` (the compact one is 64px since 2026-11-18).
- **Settings is a dialog over the view** (app-settings.js): the touch check
  that drawer navigation focuses the new view goes to a page (Briefing and
  routines) instead. Apps is opened from the navigation, not the panel's
  tab of the same name. A splitter drag is checked by how far it moved.
- **Side by side, the panel closes itself** ("Close panel"); the bar's
  "Close work" is shown only when the panel covers the conversation.
- **A newcomer's onboarding window** is closed first, as screens.mjs does.
- **The admin step-up is checked where sign-in is**: a person kept by the
  identity provider confirms with their provider password (guard.rs,
  step_up). The flow had typed a missing password since 2026-11-11.
- **Nova pages have no lone close; the rail is the way out**
  (2026-11-26-nova-has-one-top-bar). nova-pages checks that the rail is in
  view on every page as it scrolls, and that its Conversations lead back to
  the conversation. An app opens by its name, since compact Nova hides the
  card's "Details →" (2026-11-27-compact-nova). Explore is a few cards now,
  so only Apps is held to scrolling under the wheel.
- **Nova's rail is 60px** (spec 4.1, 2026-11-26-nova-matches-its-spec).
- **A finished result shows open in the conversation**
  (2026-11-23-rich-agent-ux-bento-and-concurrency); the volume check had
  still wanted it folded.
- **The responsive shell check runs in Classic.** Its widths, the expanded
  navigation and its Collapse button, and the 360px panel are Classic's;
  Nova's rail and panel have their own checks (nova-rail.mjs,
  nova-screens.mjs).

- **A send in flight shows the Stop square** (chat-composer.js): the
  continuity check reads `#send.is-stop` where it had wanted a disabled
  Send, and waits for Magnus's answer before typing what it sends next,
  since text typed during a run steers it.
- **The person's own message brings them to the latest** (a245a076), so
  the reader-anchor step's new data is Magnus's answer, which the fake
  model gives a moment after the message.

## Reason
A check that waits on a control the app removed on purpose proves nothing
and hides real faults behind it.
