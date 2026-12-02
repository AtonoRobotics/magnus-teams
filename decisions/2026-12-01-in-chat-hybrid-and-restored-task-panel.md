# In-chat live work strip, finished task link, and restored right-side task panel

## What was wrong
- `f5237df` (`2026-12-01-tasks-are-a-page-with-their-steps-shown.md` and `2026-12-01-the-chat-shows-each-step-and-its-evidence.md`) removed the right-side Inspector panel's `Tasks` tab and `taskView` without authorization, added a redundant `#/tasks` full-page clone of the right-side panel's task list, and opened a flat wall of every raw tool call under every finished chat answer.
- The Task page (`#/task/{id}`) became a single-column copy of the side panel rather than a clear, human-readable step-by-step view with evidence, files, and future steps linked directly from the task in chat.

## Choice
- **In chat while running (`desktop/ui/evidence.js`, `desktop/ui/app-chat.js`, `desktop/ui/chat.css`):** Show a compact Antigravity-style live work strip (live status dot, plain-English active step headline, step count, and rotating chevron dropdown). Expanding the chevron reveals consecutive identical operations grouped together (`doing (N)`), each expandable to inspect individual calls.
- **In chat once finished (`answerWork`):** Remove the live dropdown and leave a single compact line under the finished answer (`✓ <plain summary> · N steps [· Checked | · M didn't work]`) that opens the task in the **right-side panel** (`data-open="task:{id}"`) alongside a direct **`Full steps →`** link to `#/task/{id}`.
- **Right-side panel restored (`desktop/ui/app-panel.js`, `desktop/ui/app-library.js`, `desktop/ui/app-shell.js`, `desktop/ui/app-boot.js`, `desktop/ui/tasks-schedules.js`):** Restore the `Tasks` tab, `taskView` (with plain-English steps/plan and an inline `Full steps →` link to `#/task/{id}`), `#/tasks` routing to the right-side panel, and remove `task_panel` from `ci/retired.txt` and `ci/retired-baseline`. Remove the redundant `#/tasks` left-nav item and `showTasks` page.
- **Task page (`#/task/{id}`, `desktop/ui/task-page.js`, `desktop/ui/pages.css`):** Linked directly from the finished task line in chat and from the right-side panel, with `← Back to chat` and `Open in side panel`. Two-column non-technical layout: **Steps** + **Plan & future steps** (`Up next`) on the left, **Result, Files & Evidence** + **Request** on the right.

## Verification
- `desktop/tests/evidence-check.mjs`, `desktop/tests/task-page-check.mjs`, `desktop/tests/stylesheet-check.mjs`, and all `desktop/tests/*-check.mjs`.
- `sh ci/ratchet.sh size` and `sh ci/ratchet.sh retired`.
