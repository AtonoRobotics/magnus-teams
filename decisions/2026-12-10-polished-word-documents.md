# Word documents carry colour, type, layout and pictures; the bar is one short row

The owner, 2026-12-10: "When I prompt to create a shared word document with a
user that has images, colors, and highly polished rich text formatting I get
what appears to be a markdown file with a top nav menu that is largely
pointless, oversized and crowding the document with useless pills."

Two causes. A document's structure held only headings, paragraphs, lists,
quotes, code, tables and bold/italic/link runs, so whatever Magnus was asked
for came out as plain Markdown-like text (the "Not yet" of
2026-12-06-magnus-writes-its-files.md). And on the owner's touchscreen the
touch rule made every bar control 44 by 44 px, so its sixteen controls
wrapped into two rows of boxes over the page.

Choice:
- A run has `color`, `highlight` (#RRGGBB), `size` (points) and `font`. A
  heading and a paragraph have `align` (left, center, right, justify); a
  paragraph has `fill`, a shaded box. A table has `header`, its heading
  row's colour, with white words on a dark one. An `image` block is a PNG or
  JPEG with `width` (inches, up to 6.5), `align` and `caption`.
- Magnus's own writers make these Word's own: run properties, paragraph
  shading and alignment, cell shading, inline pictures in word/media with a
  Caption-styled line. A PDF draws the same, its pictures as image objects.
  Word files read back to the same structure.
- Magnus names a picture rather than sending its bytes: the id
  `image_generate` gave it (waited for while it is being made, and only the
  person's own), or `media:N`, the Nth picture already in the document, which
  is how `artifact_read` shows pictures. The kept document holds them as data
  URLs. Bad colours, sizes and pictures are refused with the reason.
- Web pictures are not fetched by the server: Magnus makes or edits a
  picture, or the person inserts one in the app.
- The app draws and keeps all of it. Its bar is one row: paragraph style,
  bold, italic, text colour, alignment and the two lists, with underline,
  strikethrough, highlight, shaded box, picture, table, link, divider, clear
  formatting and undo in its + menu. On a touchscreen each control is 34 px,
  and the version stepper shows only once there is an older version.
- Artifact saves take up to 64 MB, for documents with pictures.
