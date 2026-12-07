# Every artifact is the file it was asked for: Word, Excel, PowerPoint or Markdown

Superseded in how an artifact is made by 2026-12-06-artifacts-are-made-as-files.md:
Magnus builds the file in its computer; it no longer writes markup.

The owner, 2026-12-06, after Word documents became their files
(2026-12-06-a-document-is-its-file.md): "do spreadsheets, slides, and all
artifacts the same way".

Until now only a Word document was kept as its file; spreadsheets and slides
came from `deliver_file` as files Magnus could not open, edit or version
afterwards. This takes over the last point of that decision.

Choice:
- An artifact is one of four files: `docx`, `xlsx`, `pptx` or `md`. Every
  version of an Office artifact is its file, kept in its event; a Markdown
  file is its text. Nothing else is stored for any of them.
- Magnus writes the content once in plain markup and the server builds the
  file from it: a Word document as an answer is written; a spreadsheet as a
  `## sheet name` line over a table per sheet, a cell starting with `=` an
  Excel formula; a presentation as slides apart by `---`, each a `# title`
  then a subtitle, bullet items, a quote, a table or text, its layout
  following from what it holds. From then on the file is the artifact:
  Magnus reads it as that markup and changes it by search and replace, and
  each change is written back into the file.
- A presentation's slides are named by their layout in the .pptx, so the
  file reads back as the slides it was.
- In the app each is drawn from its file's parts (`{"word"}`, `{"sheet"}`,
  `{"slides"}`) and edited where it is shown, with a bar of its own: text
  formatting for a document; rows, columns and sheets for a spreadsheet;
  slides and lists for a presentation. Saving writes a new file of its
  kind. Download gives the file itself; a presentation's PDF export is its
  slides.
- Two changes at once merge unit by unit: a document's blocks, a
  spreadsheet's rows, a presentation's slides.
- What the parts cannot hold (cell colours, charts in a sheet, images on a
  slide) is not kept; those are the next things to add, not reasons to keep
  a second copy beside the file.
