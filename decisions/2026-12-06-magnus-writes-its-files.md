# Magnus writes its files itself, from content in each file's own structure

The owner, 2026-12-06, after artifacts were built in the sandbox with
python-docx, openpyxl, python-pptx, reportlab and LibreOffice: "Why is the
requirement not being followed? No programs outside of magnus are used to
create the artifacts." Before that: "Magnus is suppose to create the doc not
use other programs" and "They are not authored in markdown."

This replaces 2026-12-06-artifacts-are-made-as-files.md, which had Magnus
build files with outside programs, and the markup of
2026-12-06-every-artifact-is-its-file.md.

Choice:
- Magnus sends an artifact's content in the file's own structure, and
  Magnus's own writers make the file from it: a Word document's blocks
  (headings, paragraphs, list items, quotes, code, tables, rules; each run of
  text bold, italic, underlined, struck, code or a link) as a .docx; a
  spreadsheet's sheets of cells, formulas kept, as a .xlsx; a presentation's
  slides as a .pptx; a document's blocks as a PDF, laid out in pages by
  Magnus's own PDF writer. A web page, drawing, CSV table or Markdown file is
  written in its own language, as its text. No outside program and no
  Markdown is used for any file but a Markdown file.
- A PDF Magnus writes keeps its document's blocks inside it, so it reads
  back as that document: Magnus reads and changes it as blocks, and the
  person edits it in the app as a document, saved as a new PDF.
- `artifact_read` gives the content in that structure with its version;
  `artifact_update` takes all of it changed, made on that version. Changes
  made since merge unit by unit (block, row, slide); a page, drawing or
  table is replaced whole. `artifact_export` gives the file.
- The sandbox route (`artifact_open`, and `artifact_create` or
  `artifact_update` from a path) is removed.
- A file the person adds (an image, a PDF made elsewhere) is kept and shown
  as it is.

Not yet: the parts hold what the writers write. Fonts, colours, column
widths, images and charts in a sheet are the next things to add to the
structure, so Magnus can set them and the app keeps them.
