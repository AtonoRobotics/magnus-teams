# 2026-11-29 — Remove dead shared-panel and stand-in UI scraps; wire real surfaces

## Choice
Removed retired `teams` scraps and fake client-side stand-in prototypes, and replaced the borrowed pieces with purpose-built modules wired to real server routes:

1. **Shared Project Home and Shared Canvas (`shared-knowledge.js`, `projects.js`, `shared-canvas.js`, `chat_routes.rs`, `project_routes.rs`)**:
   - Deleted `desktop/ui/shared-panel.js` (`boardHtml`, `routinesHtml`, `progressBar`, `SharedPanel.load`), the retired server endpoints `GET /v1/workspaces/{ws}/panel`, `POST /v1/workspaces/{ws}/tasks`, `PUT`/`DELETE /v1/workspaces/{ws}/tasks/{id}`, `POST /v1/workspaces/{ws}/files/{name}/project`, sub-project creation in `POST /v1/workspaces/{ws}/start`, and dead `Kernel::panel_delegations` in `whisper.rs`.
   - `GET /v1/workspaces/{ws}/home` now includes `files` (filtered by `w.sees_file` with `coedit::listed`), so `#/shared/:ws` (`Projects.showShared`) loads files, `Coedit.choice()` / `Coedit.upload()`, and Shared Knowledge (`desktop/ui/shared-knowledge.js`) directly without `/panel`.
   - `SharedCanvas.view()` now renders only the views that belong beside an open shared conversation: `settings` (People + Shared Apps), `search`, and `activity`. Legacy `#/shared/:ws/p/...`, `/files`, and `/knowledge` hashes resolve to `#/shared/:ws`.
   - Shared message entries set `may.task = false` (`crates/magnus/src/shared/may.rs`); tasks belong to each person's own Magnus (`Branch` takes a shared message into a personal chat).
   - Server-side `crates/magnus/src/shared/routines.rs` and `routine_sweep.rs` remain compiled solely because `tests/invariants/tests/inv8_team.rs` Test 40 exercises `POST /v1/workspaces/{ws}/routines`; `decisions/2026-11-29-inv8-drops-shared-routines.patch` removes Test 40 so `routines.rs` and `routine_sweep.rs` can be deleted once the owner applies it (`Change::Routine` and `Change::RoutineRemoved` stay as event readers).

2. **Document Editor (`doc-editor.js` replacing `split-coedit.js`)**:
   - Deleted `desktop/ui/split-coedit.js` (whose client-side companion fabricated fake diff hunks and `"Magnus: Staged a tracked diff hunk..."` messages without calling the server, forcing `coedit.js` to pass `companion: false`).
   - Added `desktop/ui/doc-editor.js` (`DocEditor.open({ title, content, onSave, onAsk })`), wired to real versioned saves in `coedit.js`, real `Server.files.upload` persistence for personal library text files in `app-files.js`, and real `Save` + `Ask in chat` composer handoff on assistant responses in `message-controls.js`. Removed the unsavable `"Scratchpad"` command from `command-bar.js`.

3. **Real server plans and permissions (`plan-surface.js`, `inline-comments.js`, `app.js`, `personal-chat.js`)**:
   - Deleted `desktop/ui/plan-surface.js`, `desktop/ui/inline-comments.js`, and `AUTONOMY_MODES` / `<select data-autonomy>` / `chosenAutonomy`. The server never read `autonomy_mode` (the selector only prepended `[Session leash: ...]` prompt text while promising write/external enforcement), and `PlanSurface` split user prompts by regex before calling the model, duplicating `nova-reasoning.js`'s rendering of real `task_plan` units.

4. **Runtime wiring fixes and retired ask cleanup**:
   - Fixed Mobile Approvals `Emergency Stop` (`mobile-approve.js`) to press the real server kill switch via `Server.admin.press("server", null)` + `adminPoll()` instead of calling `adminStop()` (which was the sign-out teardown in `admin.js`).
   - Fixed `CommandBar` `"Keyboard shortcuts"` calling undefined `Layout.openShortcutsModal()` instead of `Workspace.openShortcutsModal()`.
   - Populated `App.files` in `refresh()` / `refreshDomains()`, wired `@file:` composer chips (`composer-commands.js`, `chat-composer.js`) to pass real `fileId` attachments on personal chat sends, and surfaced `#/you` in both the sidebar (`UI.brain`) and `CommandBar`.
   - Removed retired open-ask kinds (`contract_change`, `review`, `policy_proposal`) from `DECISION_KINDS`, `WAITING`, and `respond()` draft cleanup, and updated `pages.css` kind colors to target active `suggestion` and `app_tools` items.

## Reason
Replaced means removed (`AGENTS.md`, `2026-11-28-replaced-means-removed.md`), the model makes the decisions (Invariant 5), and the UI shows no theater (`2026-11-28-ui-without-ceremony.md`). Shared routines and workspace task boards belonged to the retired shared-agent design, while `SplitCoedit`, `PlanSurface`, and `<select data-autonomy>` were client-side stand-ins that mimicked server behavior or promised unenforced controls. Removing the scraps and wiring `SharedKnowledge`, `DocEditor`, `@file:`, `#/you`, and `Emergency Stop` directly to real server routes leaves one honest implementation per feature.
