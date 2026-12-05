# Artifact review fixes

A review of artifacts step 1 (decisions/2026-12-05-artifacts.md) found:

- **Taint was lost.** An artifact's events kept no record of what its
  writer had read, and `artifact_read` answered as the person's own words.
  A page's injected instruction written into an artifact then had the
  person's authority in a later clean run, and mail in a report could be
  posted where others read. `Made` and `Edited` now carry the writing run's
  label and private sources (serde-default fields; old events read as
  clean). The artifact keeps the join of every version's: an edit never
  cleans it. `artifact_read` and `artifact_list` return with that label, so
  the reading run takes it on (`Kernel::result_labelled`).
- **Delete deleted nothing.** Only the ledger forgot the artifact; every
  version's title and text stayed in the content store. A delete now writes
  the removal's record with it and deletes those rows, then scrubs backups,
  as removing a commitment does. The app's question already said "and all
  its versions".
- **A merge skipped the write checks.** Two changes within the limit could
  merge past it, or into a block that does not draw. The merged text is
  checked before it lands.
- **The editor after a merged save** kept the old base and text, so the
  person's next save conflicted with their own. It now shows the merged
  text and saves on the version it became. A conflict keeps the person's
  text in the editor instead of telling them to close it.
- **PDF page escaping.** Only `</` was escaped in the page's data script;
  `<!--<script` in a document broke the export. Every `<` is escaped now.

Tests: `artifact::tests::{an_artifact_carries_what_its_writer_had_read,
a_deleted_artifact_s_versions_are_gone, what_a_merge_makes_is_checked_too,
a_document_s_text_never_opens_markup_in_its_page}`,
`desktop/tests/artifacts-page-check.mjs` (merged save).
