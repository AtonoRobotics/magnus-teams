# Documents have formatting, versions and copy, as Claude's do

The owner, 2026-12-06: "download says not a file. artifacts need to have
formatting and full features like claude."

Download: the app's native side fetches as a file only the routes listed in
`desktop/src-tauri/src/files.rs`. A document's Word file, the Export
everything file, a composed document's export and an app's definition were
never listed, so each said "not a file". They are listed now, and
`desktop/tests/download-routes-check.mjs` fails when a `Magnus.download` in
the UI names a route that list does not know.

Features, matching what Claude offers on an artifact:
- A formatting bar while editing (`artifact-format.js`): text, headings 1–3,
  bold, italic, strikethrough, bulleted and numbered lists, quote, code
  block, link, table, divider, undo and redo, plus the usual shortcuts. It
  offers only what Markdown keeps, since the document is saved as Markdown.
- Versions: ‹ Version n of m › steps through earlier versions as they were,
  and Restore this version makes one the newest. An earlier version is not
  edited.
- Copy puts the text of the version shown on the clipboard.
