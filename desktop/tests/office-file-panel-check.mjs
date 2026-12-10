// A Word, Excel or PowerPoint file kept in Files opens in the side panel as
// it looks: the server reads it into its parts (GET /v1/files/{id}/view) and
// the panel draws them with the renderers artifacts use, not as a page of
// plain text (decisions/2026-12-10-presentations-render-in-magnus.md).
import { createRequire } from "node:module";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const require = createRequire(import.meta.url);
globalThis.WordDoc = require("../ui/word-doc.js");
const SlideDoc = require("../ui/slide-doc.js");

const panel = readFileSync(new URL("../ui/app-panel.js", import.meta.url), "utf8");
assert.match(panel, /isOfficeFile\(f\.name\)\) \{ const frame = \$\("#fview", el\); frame\.srcdoc = Artifacts\.page\(await Server\.files\.view\(id\), f\.name\)/, "the panel draws an Office file's parts with the artifact renderers");
const artifacts = readFileSync(new URL("../ui/artifacts.js", import.meta.url), "utf8");
assert.match(artifacts, /const page = \(parts, title\) => pageOf\(parts, title, false\);/, "as the Artifacts page draws them");
assert.match(artifacts, /word: WordDoc, sheet: SheetDoc, slides: SlideDoc, pdf: WordDoc/);
const compose = readFileSync(new URL("../ui/compose.js", import.meta.url), "utf8");
assert.ok(!/office/.test(compose), "no text-only drawing of Office files is left");

// A deck from PowerPoint, as the server reads it: blank slides of shapes in
// a 4:3 size, drawn where they are, in their colours.
const deck = {
  size: { width: 10, height: 7.5 },
  slides: [{
    layout: "blank", background: "#EEECE1",
    shapes: [
      { kind: "rect", x: 0, y: 93.33, w: 100, h: 6.67, fill: "#4F81BD" },
      { kind: "text", x: 5, y: 4, w: 90, h: 16.67, anchor: "middle", body: [{ runs: [{ text: "Quarterly review", size: 44, color: "#000000", font: "Cambria" }], align: "center" }] },
      { kind: "table", x: 5, y: 73, w: 43.74, h: 11.67, rows: [["Item", "Cost"], ["Lodge", "1200"]] },
    ],
  }],
};
const page = SlideDoc.page(deck, "review.pptx");
assert.ok(page.includes("--slide-pt:720;--slide-ratio:10 / 7.5"), "the deck's own size");
assert.ok(page.includes("@page { size: 10in 7.5in; margin: 0; }"), "printed on paper its own size");
assert.ok(page.includes('data-anchor="middle"') && page.includes("Quarterly review"), "the title, set in the middle of its box");
assert.ok(/data-kind="table"[^>]*>.*<td[^>]*>Lodge<\/td>/s.test(page), "its table");
assert.ok(page.includes("#4F81BD") && page.includes("#EEECE1"), "its colours and background");
assert.ok(SlideDoc.page(deck, "", { still: true, grid: true }).includes('<body class="still grid"'), "a still drawing, for pictures and print");
console.log("office-file-panel-check: ok");
