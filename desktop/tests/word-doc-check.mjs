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
assert.ok(html.includes("<tr><th>Week</th><th>Goal</th></tr><tr><td>1</td>"), "a table's first row is its heading");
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
    querySelectorAll(sel) { const out = []; const walk = x => x.children.forEach(c => { if (c.tagName.toLowerCase() === sel) out.push(c); walk(c); }); walk(n); return out; },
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
console.log("word doc ok");
