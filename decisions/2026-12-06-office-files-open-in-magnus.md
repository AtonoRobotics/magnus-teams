# Office files open in Magnus, in the side panel

The owner, 2026-12-06: "The whole point of these artifacts in magnus is to use
them in magnus and not need any external program." "The files should open in
magnus in a side panel same as claude or chat gpt."

The side panel already drew PDFs, images and text files. A Word, Excel or
PowerPoint file opened to an empty frame, so the only way to read one was to
download it and open Office.

Choice: the server reads the file back (`artifact/ooxml/view.rs`, no
dependency beyond `flate2`, which the crate already has) and draws its words,
headings, lists and tables as plain HTML at `GET /v1/files/{id}/view`. The
panel shows that in its sandboxed frame. Nothing in the file runs: only its
text is taken, escaped, and placed in our own tags. Layout, images and styles
are not drawn; the words and structure are what a person reads in a panel,
and Download still gives the file itself.

Two display fixes went with it:
- A file's card names its kind in people's words ("Word document"), not its
  media type (`application/vnd.openxmlformats-…`).
- The share review shows each private answer as plain words, without the
  `**` and backticks of its Markdown.
