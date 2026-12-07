# Artifacts are made as the files they are, not written in Markdown

Superseded by 2026-12-06-magnus-writes-its-files.md: no program outside
Magnus makes an artifact; Magnus writes each file itself.

The owner, 2026-12-06, after spreadsheets and presentations were built from
markup Magnus wrote: "I think you aren't grasping the requirement. This is not
a markdown file creator. The artifacts being created are word, excel, power
point, pdf, and the other artificats that claude can create." and "They are
not authored in markdown."

This replaces how an artifact is made in
2026-12-06-every-artifact-is-its-file.md and 2026-12-06-a-document-is-its-file.md:
Magnus no longer writes markup that the server turns into a file.

Choice:
- Magnus builds the file in its own computer, as Claude builds its files:
  python-docx, openpyxl, python-pptx, reportlab and LibreOffice are in the
  sandbox image, and a page or drawing is written out. `artifact_create`
  keeps that file (`path`, its kind from its extension) as the artifact.
  Markdown is used only for a Markdown file.
- An artifact is one of: a Word document (.docx), spreadsheet (.xlsx),
  presentation (.pptx), PDF (.pdf), web page (.html), drawing (.svg), image
  (.png, .jpg), CSV table (.csv) or Markdown file (.md). Each is checked to be
  the file its name says, and kept as it is, up to 20 MB.
- To change one, Magnus puts its current version, with the person's own
  edits, back in its computer (`artifact_open`), changes the file there, and
  keeps it as the next version (`artifact_update`, on the version it opened).
  A Word document, spreadsheet or presentation changed since merges unit by
  unit as before; any other file is replaced whole, and a change made on an
  older version of one is refused with the version it is at now.
- `ui_edit` changes only an answer's named block; `artifact_export` gives the
  artifact's own file. Converting to another format is done in the computer.
- In the app, Word, Excel and PowerPoint files are drawn and edited as
  before. A PDF opens in the app's PDF viewer; a web page, drawing, image or
  CSV table is shown as it is, with no Edit, and Magnus changes it.
- `deliver_file` stays for files that are not artifacts (CAD models,
  archives, audio and the like).

Not yet: the app's editor writes a Word, Excel or PowerPoint file again from
the parts it holds, so formatting the editor does not show (fonts, colours,
images, charts in a sheet) is lost when the person saves an edit in the app.
Keeping the rest of the original file around the edited parts is next.
