// Spreadsheets and presentations in the app (desktop/ui/sheet-doc.js,
// slide-doc.js): drawn from their files' parts and read back into them
// after editing, so they are saved as .xlsx and .pptx files (owner,
// 2026-12-06: "do spreadsheets, slides, and all artifacts the same way").
import { createRequire } from "node:module";
import assert from "node:assert/strict";
const require = createRequire(import.meta.url);
const SheetDoc = require("../ui/sheet-doc.js");
const SlideDoc = require("../ui/slide-doc.js");

// A spreadsheet, drawn as Excel shows it from its file's sheets
// (decisions/2026-12-11-spreadsheets-are-spreadsheets.md): a formula bar,
// column letters and row numbers, each cell's look, widths, merges, frozen
// rows and a tab per sheet. A cell shows what the engine worked out and
// keeps what was typed. Edited in a real browser: artifact-editor-check.mjs.
const wb = { sheets: [
  { name: "Costs", columns: [24, null], freeze: "A2", merge: ["A4:B4"], rows: [
    [{ v: "Item", bold: true, fill: "#1F4E79", color: "#FFFFFF" }, "Cost"],
    ["Trucks", { v: "1200", shown: "$1,200.00", kind: "number", format: "currency" }],
    ["Sum", { v: "=SUM(B2:B2)", shown: "$1,200.00", kind: "number", border: { top: "thin", bottom: "double" } }],
    ["Merged note"],
    ["Broken", { v: "=1/0", shown: "#DIV/0!", kind: "error" }],
  ] },
  { name: "Notes", rows: [["Note"], ["a < b & c"]] },
] };
const html = SheetDoc.html(wb);
assert.ok(html.includes('class="s-in"') && html.includes('class="s-ref"'), "a formula bar and a cell box");
assert.ok(html.includes('<label for="s-tab-0" data-i="0">Costs</label>') && html.includes('<label for="s-tab-1" data-i="1">Notes</label>'), "a tab for each sheet");
assert.ok(html.includes("<th>A</th><th>B</th>") && html.includes('<th class="rn">3</th>'), "letters and row numbers");
assert.match(html, /<td data-r="2" data-c="1" data-v="=SUM\(B2:B2\)" data-st="[^"]*double[^"]*" class="n"[^>]*>\$1,200\.00<\/td>/, "a formula shows its result and keeps the formula and its look");
assert.match(html, /<td data-r="4" data-c="1" data-v="=1\/0" class="e"[^>]*>#DIV\/0!<\/td>/, "an error is marked");
assert.match(html, /<td data-r="0" data-c="0" data-v="Item"[^>]*style="top:22px;font-weight:700;color:#FFFFFF;background-color:#1F4E79;"/, "a frozen row sticks; a cell's look is drawn");
assert.match(html, /<td data-r="3" data-c="0" data-v="Merged note"[^>]*colspan="2"/, "a merge spans its cells");
assert.ok(!html.split('data-name="Notes"')[0].includes('data-r="3" data-c="1"'), "and the cells under it are not drawn");
assert.ok(html.includes('<col style="width:173px" data-w="24">'), "a column's width in characters, as Excel draws it");
assert.match(html, /box-shadow:inset 0px 1px 0 #000000,inset 0px -1px 0 #000000,inset 0px -2px 0 #fff,inset 0px -3px 0 #000000/, "a thin line above and a double below");
assert.ok(html.includes("a &lt; b &amp; c"), "cells are escaped");
assert.match(SheetDoc.html({ sheets: [{ name: "x", rows: [[{ v: "y", color: "red;background:url(x)" }]] }] }), /data-v="y"[^>]* style="">y</, "only #RRGGBB colours are drawn");
assert.deepEqual([0, 25, 26, 701].map(SheetDoc.letters), ["A", "Z", "AA", "ZZ"]);
assert.deepEqual([SheetDoc.at("B3"), SheetDoc.at("$AA$10"), SheetDoc.at("A0")], [[2, 1], [9, 26], null]);
assert.deepEqual(SheetDoc.area("C5:A1"), [0, 0, 4, 2]);
assert.match(SheetDoc.page(wb, "Budget"), /^<!doctype html>.*<title>Budget<\/title>/s);
assert.equal(SheetDoc.plain(wb).split("\n").slice(0, 3).join("|"), "Item\tCost|Trucks\t$1,200.00|Sum\t$1,200.00", "Copy takes what cells show, as a spreadsheet pastes them");

// A formula's references moved as Excel moves them.
const SheetRefs = require("../ui/sheet-refs.js");
assert.equal(SheetRefs.moved("=B2*$C$1+SUM(A$1:A2)", 2, 1), "=C4*$C$1+SUM(B$1:B4)", "copied: relative references move, $ ones stay");
assert.equal(SheetRefs.moved('=IF(A1="B2",A1,Costs!B2)', 1, 0), '=IF(A2="B2",A2,Costs!B3)', "words in quotes are not references");
assert.equal(SheetRefs.moved("=A1", -1, 0), "=#REF!", "moved off the sheet");
const ins = { name: "Costs", here: true, axis: "row", at: 2, n: 1 };
assert.equal(SheetRefs.shifted("=SUM(B2:B3)+B1", ins), "=SUM(B2:B4)+B1", "a row inserted in a range grows it");
assert.equal(SheetRefs.shifted("=Costs!B3+B3", { ...ins, here: false }), "=Costs!B4+B3", "from another sheet, only references to this one move");
assert.equal(SheetRefs.shifted("=SUM(B2:B4)+B3", { ...ins, n: -1 }), "=SUM(B2:B3)+#REF!", "a row deleted: a range shrinks, a cell in it is gone");
assert.equal(SheetRefs.shifted("=SUM(A1:C1)", { ...ins, axis: "col", at: 1, n: -2 }), "=SUM(A1:A1)", "columns deleted from a range");
assert.equal(SheetRefs.shifted("=LOG10(A1)", ins), "=LOG10(A1)", "a function's name is not a reference");
assert.equal(SheetRefs.renamed("=Costs!B2+'Costs'!A1+Other!A1", "costs", "Q1 Costs"), "='Q1 Costs'!B2+'Q1 Costs'!A1+Other!A1", "a sheet renamed in every formula");

// A presentation: each slide placed, sized and coloured as its .pptx is
// (crates/magnus/src/artifact/ooxml/slide_layout.rs), in the theme's colours.
const run = text => ({ text });
const deck = { theme: { accent: "#C2410C", heading_font: "Georgia" }, slides: [
  { layout: "title", title: "Pilot", subtitle: "Two weeks", notes: "Say hello" },
  { layout: "bullets", title: "Steps", body: [{ runs: [run("Book "), { text: "trucks", bold: true, color: "#C2410C", size: 28 }], bullet: true }, { runs: [run("Call <depot>")], bullet: true, level: 1 }] },
  { layout: "section", title: "Part two" },
  { layout: "quote", body: [{ runs: [run("Start small.")] }], subtitle: "Jillian" },
  { layout: "table", title: "Costs", table: [["Item", "Cost"], ["Trucks", "1200"]] },
  { layout: "chart", title: "Growth", chart: { kind: "bar", labels: ["Q1", "Q2"], series: [{ name: "Sales", values: [3, 5] }] } },
  { layout: "stats", title: "In numbers", stats: [{ value: "42", label: "people" }, { value: "3", label: "days" }] },
  { layout: "blank", background: "#0F172A", shapes: [{ kind: "rounded", x: 10, y: 20, w: 40, h: 25, fill: "#FDE68A", body: [{ runs: [run("Day one")] }] }] },
] };
const shtml = SlideDoc.html(deck);
assert.equal((shtml.match(/<section class="slide"/g) || []).length, 8);
assert.ok(shtml.includes('data-role="title" style="left:8%;top:28%;width:84%;height:24%;font-size:calc(44 * var(--pt));font-weight:700'), "a title slide's title is where and as big as PowerPoint draws it");
assert.ok(shtml.includes("font-family:'Georgia'"), "headings are in the theme's heading font");
assert.ok(shtml.includes('<p class="pt" data-bullet>Book <strong><span style="color:#C2410C;font-size:calc(28 * var(--pt))">trucks</span></strong></p>'), "a run keeps its look, its size scaled with the slide");
assert.ok(shtml.includes('data-level="1"') && shtml.includes("Call &lt;depot&gt;"), "points keep their level; words are escaped");
assert.match(shtml, /data-layout="section"[^>]*style="background:#C2410C;color:#FFFFFF/, "a section slide is the accent, in white");
assert.ok(shtml.includes("<th style=\"background:#C2410C;color:#FFFFFF\">Item</th>"), "a table's heading row is the accent");
assert.ok(/data-role="chart"[^>]*data-chart="\{&quot;kind&quot;:&quot;bar&quot;/.test(shtml) && shtml.includes("<rect"), "a chart is drawn and keeps its numbers");
assert.equal((shtml.match(/data-role="stat"/g) || []).length, 2);
assert.ok(shtml.includes('data-kind="rounded" data-fill="#FDE68A"') && shtml.includes("left:10%;top:20%;width:40%;height:25%"), "a shape is where it was put");
assert.ok(shtml.includes('<aside class="notes"><p>Say hello</p></aside>'), "speaker notes are under their slide");
assert.ok(shtml.includes('<span class="n" contenteditable="false">8</span>'), "slides are numbered, not as content");
assert.match(SlideDoc.page(deck, "Pilot"), /^<!doctype html>.*<title>Pilot<\/title>.*data-theme="\{&quot;accent&quot;/s);
assert.equal(SlideDoc.mix("#000000", "#FFFFFF", 0.5), "#808080", "colours mix as the server mixes them");
assert.match(SlideDoc.plain(deck), /^Pilot\nTwo weeks\n\nSteps\n• Book trucks\n• Call <depot>/);
assert.deepEqual(SlideDoc.LAYOUTS.map(l => l[0]), ["title", "section", "bullets", "two_column", "picture", "cover", "quote", "table", "chart", "stats", "blank"], "every layout the server has");
console.log("sheet and slide docs ok");
