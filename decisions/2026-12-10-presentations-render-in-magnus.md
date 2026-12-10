# Presentations render in Magnus, from any PowerPoint file

Owner, 2026-12-10: "The rendering should be a part of magnus. There are not external programs required. Magnus already has the ability to create these elements. It just needs to be extended and properly built."

## The choice

One renderer draws every presentation: `desktop/ui/slide-doc.js`, with the runs it shares with `word-doc.js`. The app edits with it. The side panel shows kept files with it. Magnus prints and photographs with it in its own offline browser. No office suite or converter is involved.

- **Any .pptx reads as it looks.** A deck Magnus wrote reads back by role, as before. A deck from PowerPoint, Keynote or Google Slides (`ooxml/pptx_foreign.rs`) reads as blank slides of shapes. Each shape is placed where its slide, layout or master puts it, and group transforms are applied. Its words take the sizes, colours, typefaces, alignment and bullets that its own run, its paragraph, the placeholder chain, the master's text styles and the presentation's default style give them. Theme colours resolve through the master's colour map, with luminance, tint and shade applied. A shape style's fill and line refs are honoured. The master's and the layout's own shapes (logos, bars) are drawn unless the slide hides them. The reader also keeps backgrounds (solid, a gradient as its first colour, or a picture), pictures, tables, charts, links, notes and the slide size. Animations, transitions, SmartArt and 3-D effects are not drawn.
- **Shapes gained `table` and `chart` kinds and an `anchor`, and a deck gained a `size`.** Magnus can now place a table or chart anywhere on a slide and size the deck to 4:3 or another shape. These round-trip through the .pptx it writes.
- **PDF and pictures come from Magnus's own browser.** `artifact/drawn.rs` writes a page with the renderer's scripts inlined and its policy set to load nothing. The sidecar's `render_html` prints it on the page's own paper (`own_paper`), so each slide is one page at its own size. It can also photograph the whole page (`full_page`, `width`). The app gets the PDF at `GET /v1/artifacts/{id}/as/pdf` ("Download PDF"). Magnus gets it through `artifact_export` with `as: "pdf"`. A Word document's PDF is still Magnus's own PDF writer.
- **Magnus can look at its slides.** `artifact_view` returns up to 6 slides drawn as one picture. This lets Magnus check its own work, the way `ui_screenshot` does for HTML blocks.
- **The side panel draws kept Office files with the real renderers.** `GET /v1/files/{id}/view` returns the file's parts and the panel draws them as the Artifacts page does. The plain-HTML reading of Office files (`ooxml/view.rs`, compose's `office` part) is removed; its zip and XML helpers live on as `ooxml/package.rs`.
- **Presentations can be shown as a slideshow.** "▶ Present" shows the deck as it is in the editor, full screen and one slide at a time, with PowerPoint's keys.

## Why

Before this, a deck from elsewhere opened as a title and some lines of text. The side panel showed it as plain text. The only PDF was the browser's print of the editor. The owner judges presentations against PowerPoint itself, and Magnus has to be self-contained. Using one renderer for editing, viewing, printing and Magnus's own checks means each of them shows exactly what the others do.
