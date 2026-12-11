// A Word document in the app (desktop/ui/word-doc.js): drawn from its
// file's parts and read back into them after editing, so it is saved as a
// Word file and never as Markdown (owner, 2026-12-06: "Markdown should not be
// used for any file but a markdown file").
import { createRequire } from "node:module";
import assert from "node:assert/strict";
const WordDoc = createRequire(import.meta.url)("../ui/word-doc.js");

const run = (text, look = {}) => ({ text, ...look });
const word = {
  blocks: [
    { type: "heading", level: 1, runs: [run("Fit-out plan")] },
    { type: "para", runs: [run("Scope: "), run("east", { bold: true }), run(" wing, "), run("signed", { underline: true }), run(" "), run("old", { strike: true }), run(" "), run("site", { link: "https://example.com/s" }), run(" "), run("bad", { link: "javascript:alert(1)" })] },
    { type: "item", ordered: false, level: 0, runs: [run("Fuel")] },
    { type: "item", ordered: false, level: 1, runs: [run("Diesel")] },
    { type: "item", ordered: true, level: 0, runs: [run("Drivers")] },
    { type: "quote", runs: [run("Keep it simple")] },
    { type: "code", lines: ["a <b>", "c"] },
    { type: "table", rows: [[[run("Week")], [run("Goal")]], [[run("1")], [run("Routes & <stops>")]]] },
    { type: "rule" },
  ],
};

// Drawn as Word prints it: each part as the element it is, every look kept.
const html = WordDoc.html(word);
assert.match(html, /^<h1>Fit-out plan<\/h1>/);
assert.ok(html.includes("<strong>east</strong>") && html.includes("<u>signed</u>") && html.includes("<s>old</s>"), html);
assert.ok(html.includes('<a href="https://example.com/s">site</a>'), "a web link is a link");
assert.ok(!html.includes("javascript:") && html.includes(" bad"), "any other link is drawn as its words");
assert.ok(html.includes("<ul><li>Fuel</li><ul><li>Diesel</li></ul></ul><ol><li>Drivers</li></ol>"), `lists nest by level and change kind: ${html}`);
assert.ok(html.includes("<pre>a &lt;b&gt;\nc</pre>") && html.includes("Routes &amp; &lt;stops&gt;"), "words are escaped");
assert.ok(html.includes(`<tr><th class="n">Week</th><th>Goal</th></tr><tr><td class="n">1</td>`), "a table's first row is its heading, a figure set right, and its heading with it");
assert.ok(html.endsWith("<hr>"));
assert.match(WordDoc.page(word, "Plan"), /^<!doctype html>.*<title>Plan<\/title>.*Calibri/s, "a whole page in Word's look");
assert.equal(WordDoc.html({ blocks: [] }), "<p><br></p>", "an empty document can still be typed into");

// A small page as the frame holds it after editing.
const T = text => ({ nodeType: 3, textContent: text });
const E = (tag, attrs = {}, ...kids) => {
  const childNodes = kids.map(k => typeof k === "string" ? T(k) : k);
  const n = {
    nodeType: 1, tagName: tag.toUpperCase(), childNodes, children: childNodes.filter(c => c.nodeType === 1),
    getAttribute: a => attrs[a] ?? null,
    classList: { contains: c => (attrs.class ?? "").split(/\s+/).includes(c) },
    // Its inline style as the page parses it: each property by its camelCase name.
    style: Object.fromEntries((attrs.style ?? "").split(";").filter(d => d.includes(":")).map(d => { const [k, ...v] = d.split(":"); return [k.trim().replace(/-(\w)/g, (_, c) => c.toUpperCase()), v.join(":").trim()]; })),
    dataset: Object.fromEntries(Object.entries(attrs).filter(([k]) => k.startsWith("data-")).map(([k, v]) => [k.slice(5), v])),
    get textContent() { return childNodes.map(c => c.textContent).join(""); },
    querySelector(sel) { return n.querySelectorAll(sel)[0] ?? null; },
    querySelectorAll(sel) { const out = []; const hit = c => sel.startsWith(".") ? c.classList.contains(sel.slice(1)) : c.tagName.toLowerCase() === sel; const walk = x => x.children.forEach(c => { if (hit(c)) out.push(c); walk(c); }); walk(n); return out; },
    hasAttribute: a => a in attrs,
    cloneNode() { return E(tag, attrs, ...kids.filter(k => !(typeof k !== "string" && k.classList.contains("w-ct")))); },
  };
  return n;
};
const chart = { type: "chart", part: "<c:chartSpace/>" };
const before = { blocks: [{ type: "para", runs: [run("x")] }, chart] };
const body = E("body", {},
  E("h2", {}, "Plan ", E("em", {}, "now")),
  E("p", {}, "Typed ", E("b", {}, "bold"), " and ", E("span", { style: "text-decoration: underline" }, "under"), E("br")),
  "loose words",
  E("ul", {}, E("li", {}, "one", E("ol", {}, E("li", {}, "one.a"))), E("li", {}, "two")),
  E("figure", { "data-chart": "1" }, E("figcaption", {}, "Chart")),
  E("blockquote", {}, "said"),
  E("pre", {}, "x\ny\n"),
  E("table", {}, E("tbody", {}, E("tr", {}, E("th", {}, "A"), E("th", {}, "B")), E("tr", {}, E("td", {}, "1"), E("td", {}, E("a", { href: "https://x.org" }, "x"))))),
  E("hr"),
  E("div", {}, E("p", {}, "inside a div")),
  E("p", {}, E("br")),
);
const back = WordDoc.read(body, before);
assert.deepEqual(back.blocks, [
  { type: "heading", level: 2, runs: [run("Plan "), run("now", { italic: true })] },
  { type: "para", runs: [run("Typed "), run("bold", { bold: true }), run(" and "), run("under", { underline: true })] },
  { type: "para", runs: [run("loose words")] },
  { type: "item", ordered: false, level: 0, runs: [run("one")] },
  { type: "item", ordered: true, level: 1, runs: [run("one.a")] },
  { type: "item", ordered: false, level: 0, runs: [run("two")] },
  chart,
  { type: "quote", runs: [run("said")] },
  { type: "code", lines: ["x", "y"] },
  { type: "table", rows: [[[run("A")], [run("B")]], [[run("1")], [run("x", { link: "https://x.org" })]]] },
  { type: "rule" },
  { type: "para", runs: [run("inside a div")] },
], "the page comes back as the document's parts; a chart comes back untouched, an empty paragraph not at all");
// The page as drawn reads back as the document it was drawn from.
const drawn = E("body", {}, E("ul", {}, E("li", {}, "Fuel"), E("ul", {}, E("li", {}, "Diesel"))), E("ol", {}, E("li", {}, "Drivers")));
assert.deepEqual(WordDoc.read(drawn, word).blocks, word.blocks.slice(2, 5), "a list drawn one level deeper reads back at its level");
assert.equal(WordDoc.plain(word).split("\n\n")[0], "Fit-out plan", "Copy takes its words");

// A designed document (decisions/2026-12-11-designed-documents.md): its title,
// callouts, figures, contents and page breaks drawn in its design, and read
// back as they were, its design kept.
{
  const look = { accent: "0F766E", heading_font: "Georgia", body_font: "Cambria", headings: [{ size_pt: 22, colour: "FFFFFF", rule: false, band: true, before_pt: 24, after_pt: 8 }], tones: [{ tone: "warning", edge: "B45309", ground: "FFF8E6" }] };
  const designed = {
    theme: { design: "bold", accent: "#0F766E" },
    blocks: [
      { type: "title", title: "Trucking pilot", subtitle: "Plan & budget", meta: "December 2026", cover: true },
      { type: "toc" },
      { type: "heading", level: 1, runs: [run("Why now")] },
      { type: "callout", tone: "warning", title: "Decision needed", runs: [run("Approve by "), run("Friday", { bold: true })] },
      { type: "stats", stats: [{ value: "$1,325", label: "Budget" }, { value: "2 weeks", label: "Pilot" }] },
      { type: "page_break" },
      { type: "table", style: "grid", rows: [[[run("Item")], [run("Cost")]], [[run("Fuel")], [run("$450")]]] },
    ],
  };
  const h = WordDoc.html(designed);
  assert.ok(h.startsWith('<header class="w-title" data-cover><p class="w-t">Trucking pilot</p><p class="w-sub">Plan &amp; budget</p><p class="w-meta">December 2026</p></header><div class="w-break" contenteditable="false" data-cover></div>'), h);
  assert.ok(h.includes('<nav class="w-toc" contenteditable="false"><p class="w-toch">Contents</p><ol><li data-l="1">Why now</li></ol></nav>'), "the contents list the headings");
  assert.ok(h.includes('<aside class="w-callout" data-tone="warning"><p class="w-ct">Decision needed</p><p>Approve by <strong>Friday</strong></p></aside>'), h);
  assert.ok(h.includes('<div class="w-stat"><span class="w-sv">$1,325</span><span class="w-sl">Budget</span></div>'), h);
  assert.ok(h.includes('<table data-style="grid">') && h.includes('<td class="n">$450</td>'), h);
  const page = WordDoc.page(designed, "Trucking pilot", look);
  assert.ok(page.includes("#0F766E") && page.includes('"Georgia"') && page.includes('"Cambria"'), "the page is drawn in the document's accent and type");
  assert.ok(page.includes("h1 { font-size:22pt; color:#FFFFFF;") && page.includes("background:#0F766E;padding:5pt 9pt"), "a Bold design sets chapter headings on a band");
  assert.ok(page.includes('.w-callout[data-tone="warning"] { border-left-color:#B45309; background:#FFF8E6; }'), "a tone's colours are the design's");
  assert.ok(page.includes(`data-theme="${JSON.stringify(designed.theme).replace(/"/g, "&quot;")}"`), "the design as set is kept on the page");
  assert.ok(WordDoc.page(designed, "x").includes("#1F4E79"), "with no look yet, Modern's");

  const back = WordDoc.read(E("body", { "data-theme": JSON.stringify(designed.theme) },
    E("header", { class: "w-title", "data-cover": "" }, E("p", { class: "w-t" }, "Trucking pilot"), E("p", { class: "w-sub" }, "Plan & budget"), E("p", { class: "w-meta" }, "December 2026")),
    E("div", { class: "w-break", "data-cover": "" }),
    E("nav", { class: "w-toc" }, E("p", { class: "w-toch" }, "Contents")),
    E("h1", {}, "Why now"),
    E("aside", { class: "w-callout", "data-tone": "warning" }, E("p", { class: "w-ct" }, "Decision needed"), E("p", {}, "Approve by ", E("strong", {}, "Friday"))),
    E("div", { class: "w-stats" }, E("div", { class: "w-stat" }, E("span", { class: "w-sv" }, "$1,325"), E("span", { class: "w-sl" }, "Budget")), E("div", { class: "w-stat" }, E("span", { class: "w-sv" }, "2 weeks"), E("span", { class: "w-sl" }, "Pilot"))),
    E("div", { class: "w-break" }),
    E("table", { "data-style": "grid" }, E("tr", {}, E("th", {}, "Item"), E("th", {}, "Cost")), E("tr", {}, E("td", {}, "Fuel"), E("td", {}, "$450"))),
  ), { blocks: [] });
  assert.deepEqual(back, designed, "read back as it was, design and all");
  assert.equal(WordDoc.read(E("body", {}, E("p", {}, "x")), designed).theme, designed.theme, "a page with no design of its own keeps the one it had");
  assert.ok(WordDoc.plain(designed).startsWith("Trucking pilot\nPlan & budget\nDecember 2026\n\n"), "a title's words copy as lines");
}
console.log("word-doc check ok: drawn, read back, designed");
