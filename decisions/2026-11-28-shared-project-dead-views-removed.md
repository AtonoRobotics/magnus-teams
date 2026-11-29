# The shared project's dead views are removed

The full-page views `showTeam` drew when `PANELS.shared` was missing (people,
activity, search and the project page with its tabs), the side panel beside a
channel (`#team-side`, which no page has) and the old `#/teams` list were
reached by nothing: shared-canvas.js always registers `PANELS.shared`, and
`#/teams` always draws `Projects.showList`. They are deleted with what only
they used: their tests, their styles, the avatar picker on the side panel's
People tab and its `Server.profile.setAvatar` wrapper.

Deleting a shared project goes one way, `Projects.deleteShared`, which the
projects list, the shared project's page and its row all use; Project
settings' Delete calls it too, and `deleteWorkspace` is gone.

"Added to the board" used to refresh the dead project page, so the open
Tasks view kept the old board. It now draws the open shared view again
(`redrawSharedPanel`), checked in message-controls-check.mjs.
