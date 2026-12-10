// Spreadsheets and presentations in the app (desktop/ui/sheet-doc.js,
// slide-doc.js): drawn from their files' parts and read back into them
// after editing, so they are saved as .xlsx and .pptx files (owner,
// 2026-12-06: "do spreadsheets, slides, and all artifacts the same way").
import { createRequire } from "node:module";
import assert from "node:assert/strict";
const require = createRequire(import.meta.url);
const SheetDoc = require("../ui/sheet-doc.js");
const SlideDoc = require("../ui/slide-doc.js");

// A small page as the frame holds it, built from the drawn HTML's shape.
const T = text => ({ nodeType: 3, textContent: text });
const E = (tag, attrs = {}, ...kids) => {
  const childNodes = kids.map(k => typeof k === "string" ? T(k) : k);
  return {
    nodeType: 1, tagName: tag.toUpperCase(), childNodes, children: childNodes.filter(c => c.nodeType === 1),
    getAttribute: a => attrs[a] ?? null,
    get textContent() { return childNodes.map(c => c.textContent).join(""); },
  };
};

// A spreadsheet: every sheet a grid with Excel's letters and row numbers,
// its header bold, a formula marked and kept as written.
const wb = { sheets: [{ name: "Costs", rows: [["Item", "Cost"], ["Trucks", "1200"], ["Sum", "=SUM(B2:B2)"]] }, { name: "Notes", rows: [["Note"], ["a < b & c"]] }] };
const html = SheetDoc.html(wb);
assert.ok(html.includes('<h2 class="s-name">Costs</h2>') && html.includes('<h2 class="s-name">Notes</h2>'), html);
assert.ok(html.includes("<th>A</th><th>B</th>") && html.includes('<th class="rn" contenteditable="false">3</th>'), "letters and row numbers are drawn, not edited");
assert.ok(html.includes('<td class="f" data-f="=SUM(B2:B2)" data-v="1200" title="=SUM(B2:B2)">1200</td>'), `a formula shows its result and keeps the formula: ${html}`);
const rows = [["Item", "Cost", "Qty", "Total"], ["A", "75", "6", "=B2*C2"], ["B", "50", "4", "=B3*C3"], ["Sum", "", "", "=SUM(D2:D3)"], ["", "", "", "=(D4-D2)/2+AVERAGE(B2:B3)"], ["", "", "", "=D6"], ["", "", "", "=D5"], ["", "", "", "=VLOOKUP(A2,A1:B3,2)"], ["x", "", "", "=A9+1"]];
assert.deepEqual(rows.map(r => SheetDoc.value(rows, r[3].slice(1))).slice(1), [450, 200, 650, 162.5, null, 162.5, null, null], "arithmetic, ranges and references; a loop, an unknown function or text is no result");
assert.ok(html.includes("a &lt; b &amp; c"), "cells are escaped");
assert.deepEqual([0, 25, 26, 701].map(SheetDoc.letters), ["A", "Z", "AA", "ZZ"]);
assert.match(SheetDoc.page(wb, "Budget"), /^<!doctype html>.*<title>Budget<\/title>/s);

// Edited: the row numbers and letters are not data; empty trailing cells go.
const grid = (...rows) => E("table", {}, E("thead", {}, E("tr", {}, E("th"), E("th", {}, "A"), E("th", {}, "B"))), E("tbody", {}, ...rows.map((r, i) => E("tr", {}, E("th", { class: "rn" }, String(i + 1)), ...r.map(c => E("td", {}, c))))));
const body = E("body", {},
  E("section", {}, E("h2", {}, "Costs"), grid(["Item", "Cost"], ["Trucks", "1300 "], ["Sum", "=SUM(B2:B2)"], ["", ""])),
  E("section", {}, E("h2", {}, "Shown"), E("table", {}, E("tbody", {}, E("tr", {}, E("th"), E("td", { "data-f": "=1+1", "data-v": "2" }, "2"), E("td", { "data-f": "=1+1", "data-v": "2" }, "5"))))),
  E("section", {}, E("h2", {}, ""), grid(["x", ""])));
assert.deepEqual(JSON.parse(JSON.stringify(SheetDoc.read(body))), { sheets: [
  { name: "Costs", rows: [["Item", "Cost"], ["Trucks", "1300"], ["Sum", "=SUM(B2:B2)"]] },
  { name: "Shown", rows: [["=1+1", "5"]] },
  { name: "Sheet3", rows: [["x"]] },
] }, "the page comes back as the sheets; a sheet with no name gets one");
assert.equal(SheetDoc.plain(wb).split("\n")[0], "Item\tCost", "Copy takes its cells as a spreadsheet pastes them");
assert.deepEqual(SheetDoc.tools.map(t => t[0]).slice(0, 5), ["row", "col", "delrow", "delcol", "sheet"]);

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
