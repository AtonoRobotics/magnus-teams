# Everything Magnus makes exports

2026-12-06. The owner: "What document types can magnus create? all should be
exportable."

## Choice

- **One exporter.** Office files come from the one OOXML writer
  (`artifact/ooxml/`): Word (`docx`), Excel (`xlsx`) and the deck's
  PowerPoint use the same zip and XML core. PDF and PNG come from the one
  renderer the artifact PDF already uses, a throwaway offline browser made
  for the export and released after it. Nothing is written with Office,
  LibreOffice or python-docx, and nothing new is installed on the server.

- **What exports as what.**
  - A document (artifact): Markdown, HTML, PDF, Word.
  - An answer in the chat: Markdown, Word, PDF (`?format=` on the existing
    entry export, both in the personal chat and in a shared chat).
  - A table, in an answer or a magnus-ui block: Excel. Numbers stay numbers;
    a code with a leading zero, a plus sign or grouping stays text.
  - A magnus-ui block (chart, stat tiles, timeline, any other): PNG, PDF,
    Word.
  - A magnus-html block: PDF, PNG.

- **Charts are native.** A `bar_chart` or `line_chart` in a Word export is a
  real Word chart, with its numbers written into the chart, not a picture.
  The deck has no chart layout, so slides have nothing to convert.

- **The control is where the thing is.** The message menu has Export as
  Markdown, Word and PDF. Every table has an Excel button. Every magnus-ui
  block has PNG, PDF and Word beside Edit with Magnus. Every magnus-html
  block has PDF and PNG. The document page has Word beside its other
  downloads.

- **The app sends what it drew.** `POST /v1/exports` takes a block's
  source, a magnus-html block, or a table's rows, makes the file, and keeps
  it ten minutes for the app to download, for that person alone. The server
  holds no export after that, and stores none in the event log: an export is
  a copy of what the person can already see.

## Why

A file to send is how most people share work outside Magnus. Making it on
the server with code we own keeps it the same on every device and keeps the
person's words off any converter service.
