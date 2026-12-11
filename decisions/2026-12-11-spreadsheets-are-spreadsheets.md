# Spreadsheets are spreadsheets

2026-12-11. The owner: "The spread sheets are still not editable formulas …
Everything is coming out as min slice not even mvp and the correct level of
magnus should be 10x better features and code quality than any other agent."

What production showed: the budget Magnus wrote on 2026-12-10 was a grid of
bare text. Its formulas had no cached results, so a preview or a phone showed
empty totals. Nothing had a number format, header, width or border. In the app,
the "formula" was a small JavaScript evaluator: it knew + - * / and a few
functions, and a formula cell could not be edited as its formula.

## The choice

**One engine, Excel's rules, on the server.** Magnus writes, reads and works out
every spreadsheet with IronCalc (`ironcalc` 0.9, MIT/Apache, pure Rust, no outside
program; it follows the owner's rule that rendering is built into Magnus). It
evaluates Excel's functions across sheets (SUMIF(S), COUNTIFS, VLOOKUP, XLOOKUP,
INDEX/MATCH, IF, TEXT, DATE, DAYS, PMT and the rest), and writes each formula
with its result, so Excel, a phone preview and the app all show the totals. The
JavaScript evaluator is removed. Replaced means removed.

**A cell is what was typed plus how it looks.** `ooxml::sheet::Cell` is `{v,
shown, kind, style}`: v is what was typed (a formula stays a formula), shown is
what the engine worked out, as the number format shows it. Its look covers
bold, italic, underline, strike, colour, fill, font, size, alignment, wrap,
number format and borders. A sheet also keeps its column widths, frozen panes
and merged cells. All of these survive a write and a read.

**Magnus names looks, not pixels.** Magnus can say `look: header`, `total`,
`title`, `input` and the rest, name a format (`currency`, `percent1`, `date`
and the rest), lay `styles` over ranges, or mark a `table`. These are resolved
into each cell's own look before the file is written, so the file holds only
what Excel holds. A sheet Magnus gives no look at all is laid out as a table:
a title, a header row on the accent, banded rows, money columns as currency, a
total row, a frozen header and fitted widths. That layout applies only to what
Magnus writes. Rows the person typed in the app stay as they typed them.

**The app edits it as Excel does** (`desktop/ui/sheet-doc.js`, `sheet-edit.js`,
`sheet-refs.js`):

- The page has a formula bar, a cell box, sheet tabs, frozen rows and columns,
  merges and each cell's look.
- Cells: pick with the mouse or the arrows, Shift to make a range. Type to
  replace, F2 or a double click to edit, and while typing a formula a click
  writes a reference.
- Shortcuts: Enter/Tab/Esc, Ctrl+arrows, Delete, Ctrl+D/R to fill, Alt+= to sum,
  Ctrl+Z/Y.
- Copy, cut and paste: a pasted formula's relative references move and its $
  references stay. Inserting or deleting rows and columns moves every reference
  past them, on every sheet; a deleted cell becomes #REF!.
- Bar: number formats, colours, fill, borders, alignment, wrap, merge, freeze,
  and adding or deleting rows, columns and sheets. Renaming a tab renames the
  sheet in every formula.

Each change goes to `POST /v1/artifacts/calc`, which runs the same engine and
returns what each cell shows. Nothing is kept until Save. The page's own
scripts stay off.

## Why not the alternatives

- **A JavaScript formula engine in the app** would be a second implementation,
  and its answers could disagree with what the file says. One engine means the
  app, the file and Excel agree.
- **LibreOffice for recalculation** would be an outside program. The owner
  ruled that out on 2026-12-10.
- **Leaving formulas without results** is what production did. Every viewer
  that does not recalculate showed blanks.
