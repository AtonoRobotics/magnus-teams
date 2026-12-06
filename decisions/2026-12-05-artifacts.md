# Artifacts: documents Magnus makes and keeps, in one store and one renderer

2026-12-05. Step 1 of `docs/proposals/2026-12-05-artifacts-and-apps.md`.
The owner's requirements: Magnus makes them itself, people may have no
office suite, as few tokens as possible, and one pipeline, not several
pieces of code doing the same thing.

## The choice

- An artifact is the person's own Markdown with magnus-ui blocks, the same
  text an answer is written in. It is kept as events (`Ev::Artifact`:
  made, edited, deleted) in `crate::artifact`. Every change is a new
  version. The text is content (`events_content.rs`), so erasing a person
  erases it.
- The `artifact` tool has five actions: create, edit, read, list and
  export. `edit` is the old `ui_edit` tool, moved, so one search-and-replace
  action changes both an artifact and a named block of an answer. `ui_edit`
  is no longer a tool of its own. Its record name stays because
  `tests/invariants/inv6_policy.rs` calls it.
- Edits are made on a base version. One made on the current version lands as
  it is. One made on an older version merges by paragraph with
  `shared::coedit::merge`, the merge shared files already use. One that
  conflicts lands nowhere, and the caller gets the head version and both
  sides of each conflict (409 in the app).
- `read` gives the outline: headings with their sizes and named blocks. With
  `section` it gives just that part. Edits are search and replace. Magnus
  never reads or writes a whole document to change part of it.
- One renderer. `desktop/ui/artifact-render.js` turns the text into
  Compose's view, and the app draws it with Compose. The server makes a PDF
  from the same three scripts (`artifact/page.rs`) in the run's offline
  browser (`render_html` with `pdf`). The app prints the same page through
  the system dialog, which also saves a PDF. No PDF writer of our own, and no
  office suite.
- HTML blocks stay in answers. An artifact holds only what the catalog
  draws, checked by `docs::problems` on every write.
- An answer whose run made or changed artifacts shows a card for each one,
  linking to the Artifacts page (`#/artifacts`).

## Why

- One format for answers and artifacts. The model already writes it, so
  there is no second language to teach it and no prompt cost.
- Outline, section read and search-and-replace keep each edit to the size
  of the change.
- A version on every change, with merge on a stale base, means the person
  and Magnus can both edit without locks and without losing work.

## Found in the installed app (test.560)

- The computers' browser never got the new sidecar. `sandbox/image.sh`
  kept the image by a hash of `sandbox/`, `crates/computerd-proto` and
  `Cargo.lock`, but `sandbox/build.sh` also copies `browser/` into it. So
  a sidecar change left the image as it was, and the first export said "the
  browser returned no PDF". The hash now covers `browser/`, and
  `ci/sandbox-image-check.sh` (fast tier) fails when build.sh copies a
  folder the hash leaves out.
- That one failed export stopped the person's whole run. A failed export
  is now the call's error result, and the run goes on.
- A save in the app was made on the version the editor opened, so the
  person's second save in one paragraph conflicted with their first. Each
  save is now made on the version the one before it left
  (`desktop/tests/artifacts-page-check.mjs`).
- The PDF printed the table's "Copy CSV" button. Compose hides its copy
  controls in print.
- A chat answer never listed the files its turn delivered: "attached to
  this chat" showed nothing there, only on the task's page. An answer now
  lists them, as a result does.

2026-12-06: deleting an artifact answers as soon as it is deleted. The
backups are rewritten without it afterwards, in the background. Before, the
answer waited for every backup to be rewritten (about 8 GB, minutes), and
the page stayed on the deleted artifact all that time.
