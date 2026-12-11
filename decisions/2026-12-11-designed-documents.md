# Documents are designed

2026-12-11. The owner: "The word docs are still coming out as plain markdown
looking and not a nicely formatted document."

What production showed: a Word file Magnus wrote was Word's default look:
headings in a blue, Calibri, thin grey table lines, no title, no page numbers,
nothing that told a reader where to look. The structure was right; the design
was absent.

## The choice

**A document has a design, and the default one is good.** `ooxml::word::Word`
gains `theme` (`word_theme::Theme`): a design (Modern, the default; Classic,
serif; Minimal; Bold, headings on accent bands), an accent colour, heading and
body typefaces, page size and orientation, header words (default the title),
footer words and page numbers ("Page N of M", default on). `Theme::look` works
it out into one `Look` (sizes, colours, spacing, each callout tone's colours),
and every writer draws from that one `Look`: the .docx writer (`docx`,
`docx_style`), the PDF writer (`pdf`) and the app's page (`GET
/v1/artifacts/{id}` sends it as `look`; `POST /v1/artifacts/look` works out a
design the person picks).

**The blocks a designed document needs:** a title block (title, subtitle, a
meta line, an accent rule; optionally a cover page), callouts in five tones,
a row of big figures (stats cards), a table of contents (Word's own TOC field,
linked to bookmarked headings) and page breaks. Tables have a style (striped,
the default; grid; plain), an accent heading row, and figures set right.

**In Word these are Word's own things:** named paragraph and table styles
(Title, Subtitle, Heading1-6, CalloutWarning, MagnusTable, MagnusStats …), a
real header and footer with PAGE/NUMPAGES fields, a TOC field, `titlePg` so a
cover has no header. A person who restyles in Word restyles everything at
once. The design itself is kept in `docProps/custom.xml` (`MagnusTheme`) so the
file reads back as the document it was, and an edit in the app or a co-edit
merge keeps it.

## Why not the alternatives

- **A template .docx shipped with Magnus** would be a second source of truth
  for styles and could not follow an accent or a design choice.
- **Inline formatting on every paragraph** looks right once but cannot be
  restyled in Word and bloats every file.
- **Leaving design to the model per document** is what production did; the
  model wrote structure and Word's defaults showed through.
