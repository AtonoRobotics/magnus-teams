# A document is the file it was asked for, and is saved as that file

The owner, 2026-12-06: "The artifacts need to be created as the file asked
for and saved as it. Markdown should not be used for any file but a markdown
file."

Until now every artifact was Markdown with magnus-ui blocks, and a Word file
was made from it on each download. Editing, the formatting bar and the
merge all worked on that Markdown, so a document could only hold what
Markdown keeps. This overrides 2026-12-05-artifacts.md on that point and
2026-12-06-documents-format-like-a-word-processor.md on the formatting bar.

Choice:
- An artifact has a format: `docx` (a Word document) or `md` (a Markdown
  file). A Word document's every version is its .docx file, kept in its
  event; nothing else is stored for it. A Markdown file is its text.
- Asked for a document, Magnus makes a Word file. It writes the content in
  the plain markup it writes answers in (headings, lists, tables, bold), and
  the server builds the Word file from that once; from then on the Word file
  is the document. Magnus reads one as that markup and changes it by
  search and replace inside one paragraph, and every change is written back
  into the Word file.
- In the app a Word document is drawn from its file (read on the server into
  its paragraphs, headings, lists, tables and charts, with bold, italic,
  underline, strikethrough, code and links), edited where it is shown with
  the formatting bar, and saved back as a new .docx version. Download gives
  the file itself.
- Two changes made at once to a Word document merge paragraph by paragraph,
  as text did.
- Documents made before this were Markdown. They are read as Word documents
  made from that Markdown, the same file their Word download gave.
- Spreadsheets and slides keep coming from `deliver_file` as files for now;
  making and editing them in place as artifacts (xlsx, pptx) is next.
