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

// A presentation: each slide as its layout draws it.
const deck = { slides: [
  { layout: "title", title: "Pilot", subtitle: "Two weeks" },
  { layout: "bullets", title: "Steps", items: ["Book trucks", "Call <depot>"] },
  { layout: "text", title: "Why", text: "Fuel rose.\nDrivers free." },
  { layout: "quote", text: "Start small.", subtitle: "Jillian" },
  { layout: "table", title: "Costs", columns: ["Item", "Cost"], rows: [["Trucks", "1200"]] },
] };
const shtml = SlideDoc.html(deck);
assert.equal((shtml.match(/<section class="slide"/g) || []).length, 5);
assert.ok(shtml.includes('data-layout="bullets"><h1>Steps</h1><ul><li>Book trucks</li><li>Call &lt;depot&gt;</li></ul>'), shtml);
assert.ok(shtml.includes("<blockquote>Start small.</blockquote>") && shtml.includes("<tr><th>Item</th><th>Cost</th></tr><tr><td>Trucks</td>"), shtml);
assert.ok(shtml.includes('<span class="n" contenteditable="false">5</span>'), "slides are numbered, not as content");

// Edited slides come back with the layout what they now hold says.
const slide = (...kids) => E("section", { class: "slide" }, ...kids, E("span", { class: "n" }, "9"));
const sbody = E("body", {},
  slide(E("h1", {}, "Pilot"), E("p", { class: "sub" }, "Two weeks")),
  slide(E("h1", {}, "Steps"), E("ul", {}, E("li", {}, "Book trucks"), E("li", {}, "Call the depot"), E("li", {}, " "))),
  slide(E("h1", {}, "Why"), E("div", { class: "text" }, E("p", {}, "Fuel rose."), E("p", {}, "Drivers free."))),
  slide(E("blockquote", {}, "Start small."), E("p", { class: "sub" }, "Jillian")),
  slide(E("h1", {}, "Costs"), E("table", {}, E("tbody", {}, E("tr", {}, E("th", {}, "Item"), E("th", {}, "Cost")), E("tr", {}, E("td", {}, "Trucks"), E("td", {}, "1300"))))),
  slide(E("h1", {}, "New"), E("ul", {}, E("li", {}))),
);
const back = JSON.parse(JSON.stringify(SlideDoc.read(sbody)));
assert.deepEqual(back.slides.slice(0, 5), [
  deck.slides[0],
  { layout: "bullets", title: "Steps", items: ["Book trucks", "Call the depot"] },
  deck.slides[2],
  deck.slides[3],
  { layout: "table", title: "Costs", columns: ["Item", "Cost"], rows: [["Trucks", "1300"]] },
]);
assert.deepEqual(back.slides[5], { layout: "title", title: "New" }, "an added slide with only a title is a title slide");
assert.match(SlideDoc.plain(deck), /^Pilot\nTwo weeks\n\nSteps\n• Book trucks/);
console.log("sheet and slide docs ok");
