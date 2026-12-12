# Presentations are real presentations

Owner, 2026-12-10: "powerpoint looks like markdown files as slides. It's
basically worthless as is. It needs to have the full formatting, colors,
images, and features of a true power point presentation or equivalent."

## Choice

A presentation's content is a deck: a theme (background, text and accent
colours, heading and body typefaces) and slides. Each slide has a layout
(title, section, bullets, two_column, picture, cover, quote, table, chart,
stats, blank) and what it holds: a title and subtitle, rich paragraphs (the
same runs a Word document has, with bullets, levels and alignment), a
picture, a table, a bar or line chart, big numbers, free shapes (text boxes,
boxes, rounded boxes, circles, arrows and pictures placed in percent of the
slide), its own background colour, and speaker notes.

Magnus writes the .pptx itself (`ooxml::pptx`): a real theme, native tables,
native charts, pictures cropped to their place, shapes, hyperlinks and notes
slides. `ooxml::slide_layout` is the one place a layout's places, sizes and
colours are decided; the app's view (`desktop/ui/slide-doc.js`) mirrors it, so
what is edited in the app is what PowerPoint shows. Every shape is named by
its role and every slide by its layout, so the file reads back exactly; a
slide from elsewhere reads as its first box for the title and the rest as
text.

In the app a presentation is edited where it is shown, with a compact bar:
layout, bold, italic, text colour, alignment, bullets, and a + menu for
slides, pictures, shapes, table rows and columns, indent, highlight, shape,
slide and theme colours, and undo. Shapes move and resize by their handles,
Tab indents. A slide is redone by Magnus on its own, its pictures named
`media:N` as in a Word document.

## Reason

The owner asked for PowerPoint's own look and features. Writing the file
ourselves keeps to the rule that no program outside Magnus makes artifacts,
and one layout module shared in shape by writer and view keeps the app and
the file the same.

The old slide fields (items, text, columns, rows) are replaced, not kept
beside the new ones.
