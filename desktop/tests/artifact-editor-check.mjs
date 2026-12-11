// The artifact editor in a real browser (desktop/ui/artifacts.js with the
// real Word, spreadsheet and slide editors and formatting bar; the server
// stubbed): each kind is open to edit as soon as it is shown, typing and the
// bar change it, Save writes the file's own parts, Magnus redoes the one
// element the caret is in and Put back undoes that, and the bar over it is
// one compact row (owner, 2026-12-07: "Verify the editor actually works.
// Each element should be editable when opened. The top nav menu needs to be
// fixed and made more compact. Each element should have an option for
// magnus to redo that element in isolation during the edit.").
//
// It runs in the fast tier (ci/fast.sh installs browser/node_modules), on
// the Chrome it finds: MAGNUS_CHROMIUM, Playwright's (Strix Beta), or the
// system's (GitHub's runners). MAGNUS_SHOTS: optional, screenshots.
import { createRequire } from "node:module";
import { readFileSync, existsSync, readdirSync } from "node:fs";
import { join, dirname } from "node:path";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const { chromium } = createRequire(import.meta.url)(join(root, "browser/node_modules/playwright-core"));
const cache = join(homedir(), ".cache/ms-playwright");
const playwrights = existsSync(cache) ? readdirSync(cache).filter(d => /^chromium-\d+$/.test(d)).sort().reverse().flatMap(d => ["chrome-linux64", "chrome-linux"].map(x => join(cache, d, x, "chrome"))) : [];
const chrome = [process.env.MAGNUS_CHROMIUM, ...playwrights, "/usr/bin/google-chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser"].find(c => c && existsSync(c));
if (!chrome) { console.error("no Chrome to drive: set MAGNUS_CHROMIUM"); process.exit(2); }
const ui = f => readFileSync(join(root, "desktop/ui", f), "utf8");

// The app's globals the viewer uses, and a server that keeps what is written
// and redoes an element as Magnus would: in its kind's own structure.
const STUBS = `
  var toasts = [], writes = [], redos = [], calcs = [];
  function route() {} const esc = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const enc = encodeURIComponent, toast = m => toasts.push(m), fontCss = () => "", look = () => [], $ = () => null, copyText = async () => {}, ask = async () => true;
  function sizeComposedFrame(f) { const d = f.contentDocument; if (d && d.body) f.style.height = (d.documentElement.scrollHeight + 4) + "px"; }
  const ArtifactRender = { documentOf: t => "<p>" + t + "</p>" }, RichText = { htmlToMarkdown: h => h }, Magnus = { download: async (p, n) => n };
  const pdfView = () => document.createElement("div"), Panel = { what: null }, drawPanel = () => {}, closePanel = () => {};
  const PNG = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
  const pt = (text, more = {}) => ({ runs: [{ text }], bullet: true, ...more });
  const DECK = { theme: { accent: "#C2410C", heading_font: "Georgia" }, slides: [
    { layout: "title", title: "Talk", subtitle: "Why", notes: "Open warmly" },
    { layout: "bullets", title: "Why", body: [{ runs: [{ text: "Cost " }, { text: "falls", bold: true, color: "#C2410C", size: 28 }], bullet: true }, pt("Time", { level: 1 }), { runs: [{ text: "Right", italic: true }], align: "right" }] },
    { layout: "picture", title: "The lodge", picture: PNG, body: [pt("Twelve rooms")] },
    { layout: "table", title: "Costs", table: [["Item", "Cost"], ["Lodge", "1200"]] },
    { layout: "chart", title: "Sign-ups", chart: { kind: "bar", labels: ["W1", "W2"], series: [{ name: "People", values: [10, 20.5] }] }, body: [pt("Doubled")] },
    { layout: "stats", title: "In numbers", stats: [{ value: "42", label: "people" }, { value: "3", label: "days" }] },
    { layout: "section", title: "Part two" },
    { layout: "blank", background: "#0F172A", shapes: [{ kind: "rounded", x: 10, y: 20, w: 40, h: 25, fill: "#FDE68A", line: "#C2410C", body: [{ runs: [{ text: "Day one" }] }] }, { kind: "picture", x: 60, y: 50, w: 30, h: 30, src: PNG }] },
  ] };
  const RICH = [
    { type: "heading", level: 1, runs: [{ text: "Spring Retreat", color: "#1F4E79", size: 28, font: "Georgia" }], align: "center" },
    { type: "para", runs: [{ text: "Plan: " }, { text: "book by Friday", bold: true, highlight: "#FFF2CC" }], align: "justify", fill: "#EAF2FB" },
    { type: "image", src: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAECAYAAACzzX7wAAAAEklEQVR4nGOQC1jwHx9moL0CAL2EQaFKZw1ZAAAAAElFTkSuQmCC", width: 2, align: "center", caption: "The lodge" },
    { type: "table", rows: [[[{ text: "Day" }], [{ text: "Plan" }]], [[{ text: "Fri" }], [{ text: "Arrive", color: "#C00000" }]]], header: "#1F4E79" },
    { type: "para", runs: [{ text: "Ends here." }] } ];
  const FILES = {
    doc: { artifact: { id: "doc", title: "Plan", format: "docx", version: 1, changed: "2026-12-07T00:00:00Z" }, word: { blocks: [
      { type: "heading", level: 1, runs: [{ text: "Plan" }] },
      { type: "para", runs: [{ text: "We will build the east wing over a long period of time." }] },
      { type: "item", ordered: false, level: 0, runs: [{ text: "Cost" }] }, { type: "item", ordered: false, level: 0, runs: [{ text: "Time" }] },
      { type: "para", runs: [{ text: "Ends here." }] } ] } },
    rich: { artifact: { id: "rich", title: "Retreat", format: "docx", version: 1, changed: "2026-12-10T00:00:00Z" }, word: { blocks: RICH } },
    book: { artifact: { id: "book", title: "Budget", format: "xlsx", version: 1, changed: "2026-12-07T00:00:00Z" }, sheet: { sheets: [{ name: "Budget", rows: [["Item", "Cost"], ["Rent", "100"], ["Power", "50"], ["Total", ""]] }] } },
    deck: { artifact: { id: "deck", title: "Talk", format: "pptx", version: 1, changed: "2026-12-07T00:00:00Z" }, slides: DECK },
  };
  const Server = { artifacts: {
    get: async id => JSON.parse(JSON.stringify(FILES[id])),
    write: async (id, body) => { writes.push([id, body]); return { id, version: 2, merged: false }; },
    version: async () => ({}), remove: async () => {},
    // The server's engine is tested in Rust (ooxml/xlsx_tests.rs); here, enough of it to show results.
    calc: async sheet => {
      calcs.push(sheet);
      const s = JSON.parse(JSON.stringify(sheet));
      for (const sh of s.sheets) {
        const val = ref => { const [, c, r] = /([A-Z])(\\d+)/.exec(ref); const x = sh.rows[r - 1]?.[c.charCodeAt(0) - 65]; return Number(typeof x === "object" && x ? (x.shown ?? x.v) : x) || 0; };
        sh.rows = sh.rows.map(row => row.map(x => {
          const v = typeof x === "object" && x ? x.v : String(x ?? "");
          let m, shown = null;
          if ((m = /^=SUM\\(([A-Z])(\\d+):[A-Z](\\d+)\\)$/.exec(v))) { shown = 0; for (let r = +m[2]; r <= +m[3]; r++) shown += val(m[1] + r); }
          else if ((m = /^=([A-Z]\\d+)\\*(\\d+)$/.exec(v))) shown = val(m[1]) * Number(m[2]);
          else if ((m = /^=([A-Z]\\d+)$/.exec(v))) shown = val(m[1]);
          else if (/^\\d+$/.test(v)) shown = Number(v);
          return shown === null ? x : { ...(typeof x === "object" && x ? x : {}), v, shown: String(shown), kind: "number" };
        }));
      }
      return { sheet: s };
    },
    redo: async (id, body) => {
      redos.push([id, body]);
      if (id === "doc") return { element: { blocks: [{ type: "para", runs: [{ text: "We build the east wing " }, { text: "by March.", bold: true }] }] } };
      if (id === "book") return { element: { cell: "=SUM(B2:B3)" } };
      return { element: { slides: [{ layout: "bullets", title: "Why now", body: [{ runs: [{ text: "Cost falls" }], bullet: true }, { runs: [{ text: "Time saved" }], bullet: true }, { runs: [{ text: "Fewer errors" }], bullet: true }] }] } };
    },
  } };`;
const html = `<!doctype html><html><head><meta charset="utf-8"><style>${ui("base.css")}${ui("chat.css")}</style></head>
<style>:root { --bg: #1c1c1e; --surface: #2c2c2e; --fg: #f2f2f7; --muted: #a1a1aa; --line: #3a3a3c; --accent: #0a84ff; }</style>
<body style="margin:0;background:var(--bg);color:var(--fg)"><div id="root" style="width:600px;padding:8px"></div>
<script>${STUBS}</script>${["word-doc.js", "sheet-doc.js", "sheet-refs.js", "sheet-edit.js", "slide-doc.js", "slide-edit.js", "slide-show.js", "artifact-format.js", "artifacts.js"].map(f => `<script>${ui(f)}</script>`).join("")}
<script>window.open1 = async id => { const r = document.getElementById("root"); r.innerHTML = ""; const v = await Artifacts.view(id); r.innerHTML = v.body; v.after(r); };</script></body></html>`;

const browser = await chromium.launch({ executablePath: chrome, args: ["--no-sandbox", "--disable-dev-shm-usage"] });
// The panel beside a chat is about 600px wide in the owner's app.
const page = await browser.newPage({ viewport: { width: 640, height: 900 } });
const errors = [];
page.on("pageerror", e => errors.push(String(e)));
const shoot = name => process.env.MAGNUS_SHOTS ? page.screenshot({ path: join(process.env.MAGNUS_SHOTS, name), fullPage: true }) : null;
await page.setContent(html);

/** Opens an artifact in the panel and waits for its page to be open to edit. */
async function open(id) {
  await page.evaluate(id => window.open1(id), id);
  // A document is open to edit in design mode; a spreadsheet when its formula bar takes typing.
  await page.waitForFunction(() => { const d = document.querySelector("#root iframe.composed")?.contentDocument; const fx = d?.querySelector(".s-in"); return fx ? !fx.readOnly : d?.designMode === "on"; }, null, { timeout: 5000 });
  const frame = page.frames().find(f => f !== page.mainFrame());
  return frame;
}
const visible = sel => page.locator(sel).isVisible();
const writes = () => page.evaluate(() => writes);

// The bar is one compact row: tools, versions and the menu in 40px or less,
// with no Edit button to press first.
let f = await open("doc");
await shoot("editor-word-open.png");
const bar = await page.locator(".art-bar").boundingBox();
const tall = await page.locator(".art-format > *").evaluateAll(xs => xs.map(x => { const r = x.getBoundingClientRect(); return `${x.tagName}.${x.className}:${Math.round(r.top)}-${Math.round(r.bottom)}`; }).join(", "));
assert.ok(bar && bar.height <= 40, `the bar is one compact row, not ${bar?.height}px (${tall})`);
assert.equal(await page.locator('[data-art="edit"]').count(), 0, "no Edit button: it is open to edit");
assert.equal(await visible('[data-art="save"]'), false, "Save shows only once it has changed");
assert.equal(await visible(".art-more > .art-menu"), false, "the rest is in the menu, closed");
// Every tool is on screen, none cut off past the bar's end.
const tools = await page.locator(".art-format > button").evaluateAll(bs => bs.map(b => { const r = b.getBoundingClientRect(), bar = b.closest(".art-bar").getBoundingClientRect(); return [b.getAttribute("aria-label"), r.width > 0 && r.right <= bar.right && r.bottom <= bar.bottom]; }));
assert.deepEqual(tools.filter(([, shown]) => !shown), [], "every tool shows in the bar");

// Typing changes the Word document, and the bar formats the selected words.
await f.locator("p", { hasText: "Ends here." }).click();
await page.keyboard.press("End");
await page.keyboard.type(" Added by typing.");
assert.equal(await visible('[data-art="save"]'), true, "Save shows once it has changed");
await f.locator("h1").selectText();
await page.locator('.art-format [data-fmt="italic"]').click();
assert.match(await f.locator("h1").innerHTML(), /<(i|em)>Plan<\/(i|em)>/, "the bar formats the words selected in the page");

// The + menu holds the rest of the formatting and the inserts: a table.
await f.locator("p", { hasText: "Ends here." }).click();
await page.keyboard.press("End");
await page.locator(".art-insert > summary").click();
await page.locator('.art-insert [data-fmt="table"]').click();
assert.equal(await f.locator("table").count(), 1, "the + menu inserts a table where the caret is");
assert.equal(await visible(".art-insert > .art-menu"), false, "and closes");
const dirtyBar = await page.locator(".art-bar").boundingBox();
assert.ok(dirtyBar && dirtyBar.height <= 40, `with Save and Discard the bar is still one row, not ${dirtyBar?.height}px`);

// The paragraph's own Redo: Magnus redoes only that element, in place.
await f.locator("p", { hasText: "east wing" }).click();
await page.locator(".art-redo").waitFor({ state: "visible", timeout: 3000 });
const chip = await page.locator('[data-redo="open"]').evaluate(b => [getComputedStyle(b).color, getComputedStyle(b.parentElement).backgroundColor]);
assert.deepEqual(chip, ["rgb(255, 255, 255)", "rgb(31, 41, 55)"], "the redo control stands out on the white page");
assert.match(await page.locator('[data-redo="open"]').getAttribute("data-tooltip"), /redo this paragraph/);
await page.locator('[data-redo="open"]').click();
await page.locator(".art-redo-ask input").fill("shorter, with the date");
await page.keyboard.press("Enter");
await f.locator("strong", { hasText: "by March." }).waitFor({ timeout: 3000 });
let [[, sent]] = await page.evaluate(() => redos);
assert.deepEqual(sent.element, { blocks: [{ type: "para", runs: [{ text: "We will build the east wing over a long period of time." }] }] }, "only the element is sent, in its structure");
assert.equal(sent.ask, "shorter, with the date");
assert.ok(sent.around.includes("Cost") && sent.around.includes("Ends here."), "with what the rest of the file says");
assert.equal(await f.locator("li").count(), 2, "the rest of the document is untouched");
await shoot("editor-word-redone.png");

// A list item is an element of its own.
await f.locator("li", { hasText: "Time" }).click();
assert.match(await page.locator('[data-redo="open"]').getAttribute("data-tooltip"), /redo this list item/);

// Save writes the document's parts: typed, formatted and redone.
await page.locator('[data-art="save"]').click();
let [[id, body]] = await writes();
assert.equal(id, "doc");
const said = JSON.stringify(body.word);
assert.ok(said.includes("Added by typing.") && /"bold":true,"text":"by March\."|"text":"by March\.","bold":true/.test(said) && said.includes('"italic":true') && said.includes('"type":"table"') && !said.includes("long period"), `the saved parts: ${said}`);
assert.equal(body.base, 1);

// Put back undoes a redo, before a save.
f = await open("doc");
await f.locator("p", { hasText: "east wing" }).click();
await page.locator('[data-redo="open"]').click();
await page.keyboard.press("Enter");
await f.locator("strong", { hasText: "by March." }).waitFor({ timeout: 3000 });
await page.locator('[data-redo="back"]').click();
assert.equal(await f.locator("p", { hasText: "long period" }).count(), 1, "Put back restores the element as it was");

// A polished document (owner, 2026-12-10: "a shared word document ... that
// has images, colors, and highly polished rich text formatting"): it is drawn
// as written, and saving it keeps every colour, size, face, highlight,
// alignment, shaded box, heading row and picture, with the bar's own colour,
// alignment and shading added.
await page.evaluate(() => { writes.length = 0; });
f = await open("rich");
await shoot("editor-word-rich.png");
assert.equal(await f.locator("h1 span").evaluate(s => [getComputedStyle(s).color, getComputedStyle(s).fontFamily].join(" ")), "rgb(31, 78, 121) Georgia", "the heading's colour and face are drawn");
assert.equal(await f.locator("figure.w-image img").evaluate(i => i.naturalWidth), 8, "the picture is drawn");
assert.equal(await f.locator("th").first().evaluate(t => getComputedStyle(t).backgroundColor), "rgb(31, 78, 121)", "the heading row is coloured");
assert.equal(await f.locator("p.w-fill").evaluate(p => getComputedStyle(p).backgroundColor), "rgb(234, 242, 251)", "the shaded box is shaded");
await f.locator("p", { hasText: "Ends here." }).selectText();
await page.locator('[data-fmt-color="foreColor"]').fill("#00b050");
await f.locator("p", { hasText: "Ends here." }).click();
await page.locator(".art-align > summary").click();
await page.locator('.art-align [data-fmt="justifyCenter"]').click();
await page.locator(".art-insert > summary").click();
await page.locator('.art-insert [data-fmt="fill"]').click();
await page.locator('[data-art="save"]').click();
[[id, body]] = await writes();
assert.equal(id, "rich");
assert.deepEqual(body.word.blocks.slice(0, 4), await page.evaluate(() => RICH.slice(0, 4)), "every look of the document is kept");
const last = body.word.blocks[4];
assert.deepEqual([last.align, last.fill, last.runs.map(r => [r.text, r.color])], ["center", "#EAF2FB", [["Ends here.", "#00B050"]]], `the bar's colour, alignment and shading are kept: ${JSON.stringify(last)}`);

// A spreadsheet, edited as Excel edits one: F2 edits a cell, a formula is
// typed and pointed at with a click, worked out by the engine; fill down and
// paste move a formula's references; a row inserted moves the total's range
// and Undo puts it back; a cell is redone by Magnus; Save writes its sheets.
await page.evaluate(() => { writes.length = 0; redos.length = 0; calcs.length = 0; });
f = await open("book");
const cell = (r, c) => f.locator(`td[data-r="${r}"][data-c="${c}"]`);
const fx = f.locator(".s-in");
await cell(1, 0).click();
assert.equal(await f.locator(".s-ref").inputValue(), "A2", "the cell box names the picked cell");
await page.keyboard.press("F2");
await page.keyboard.press("End");
await page.keyboard.type(" and rates");
await page.keyboard.press("Enter");
assert.equal(await cell(1, 0).getAttribute("data-v"), "Rent and rates", "F2 edits what the cell holds");
await cell(1, 2).click();
await page.keyboard.type("=B2*2");
await page.keyboard.press("Enter");
await cell(1, 2).filter({ hasText: "200" }).waitFor({ timeout: 3000 });
assert.ok((await page.evaluate(() => calcs.length)) > 0, "an edit is worked out by the engine");
await cell(1, 2).click();
assert.equal(await fx.inputValue(), "=B2*2", "the formula bar shows the formula behind the result");
await page.keyboard.press("Shift+ArrowDown");
await page.keyboard.press("Control+d");
assert.equal(await cell(2, 2).getAttribute("data-v"), "=B3*2", "fill down moves a formula's references");
await cell(1, 3).click();
await page.keyboard.type("=");
await cell(1, 1).click();
assert.equal(await cell(1, 3).textContent(), "=B2", "a click while typing a formula writes the cell's reference");
await page.keyboard.press("Enter");
await cell(1, 3).filter({ hasText: "100" }).waitFor({ timeout: 3000 });
// Copied and pasted: relative references move with it.
await cell(1, 2).click();
const copied = await f.evaluate(() => { const dt = new DataTransfer(); document.dispatchEvent(new ClipboardEvent("copy", { clipboardData: dt, bubbles: true })); return dt.getData("text/plain"); });
assert.equal(copied, "200", "Copy takes what the cell shows");
await cell(2, 4).click();
await f.evaluate(t => { const dt = new DataTransfer(); dt.setData("text/plain", t); document.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true })); }, copied);
assert.equal(await cell(2, 4).getAttribute("data-v"), "=D3*2", "a formula pasted from the sheet moves its references");
await page.keyboard.press("Delete");
assert.equal(await cell(2, 4).getAttribute("data-v"), null, "Delete clears the cell");
// The total, redone by Magnus: it is sent with where it is.
await cell(3, 1).click();
assert.match(await page.locator('[data-redo="open"]').getAttribute("data-tooltip"), /redo this cell/);
await page.locator('[data-redo="open"]').click();
await page.locator(".art-redo-ask input").fill("the total");
await page.keyboard.press("Enter");
await cell(3, 1).filter({ hasText: "150" }).waitFor({ timeout: 3000 });
[[, sent]] = await page.evaluate(() => redos);
assert.ok(sent.around.includes('column "Cost"') && sent.around.includes('row "Total"'), `the cell is sent with where it is: ${sent.around}`);
// A row inserted above Power: the total's range grows; Undo puts it back.
await cell(2, 0).click();
await page.locator(".art-format .art-insert summary").click();
await page.locator('[data-fmt="rowabove"]').click();
assert.equal(await cell(4, 1).getAttribute("data-v"), "=SUM(B2:B4)", "a row inserted inside a range grows it");
assert.equal(await cell(3, 2).getAttribute("data-v"), "=B4*2", "and a formula below it moves");
await f.locator("body").focus();
await page.keyboard.press("Control+z");
assert.equal(await cell(3, 1).getAttribute("data-v"), "=SUM(B2:B3)", "Undo puts the sheet back");
// Bold from the bar, a number format from its menu.
await cell(3, 1).click();
await page.locator('.art-format [data-fmt="bold"]').click();
await page.locator('.art-format select[data-fmt-own="format"]').selectOption("currency");
await shoot("editor-sheet.png");
await page.locator('[data-art="save"]').click();
[[id, body]] = await writes();
assert.deepEqual(body.sheet.sheets[0].rows, [["Item", "Cost"], ["Rent and rates", "100", "=B2*2", "=B2"], ["Power", "50", "=B3*2"], ["Total", { v: "=SUM(B2:B3)", bold: true, format: "currency" }]], JSON.stringify(body));

// A presentation: drawn as PowerPoint draws it and read back as it was, every
// slide, run, picture, table, chart, number, shape and note; a slide is
// redone on its own; the bar lays out, bullets, indents and adds; a shape is
// dragged; Save writes the slides.
await page.evaluate(() => { writes.length = 0; redos.length = 0; });
f = await open("deck");
const frameBody = () => document.querySelector("#root iframe.composed").contentDocument.body;
assert.deepEqual(await page.evaluate(`SlideDoc.read((${frameBody})())`), await page.evaluate(() => DECK), "the drawn page reads back as the presentation");
const title = await f.locator('[data-role="title"]').first().boundingBox(), slide = await f.locator("section.slide").first().boundingBox();
assert.ok(Math.abs((title.x - slide.x) / slide.width - 0.08) < 0.01 && Math.abs((title.y - slide.y) / slide.height - 0.28) < 0.01, `a title is where PowerPoint puts it: ${JSON.stringify([title, slide])}`);
const sizes = await f.locator('[data-role="title"]').first().evaluate(e => [parseFloat(getComputedStyle(e).fontSize), e.closest("section").getBoundingClientRect().width]);
assert.ok(Math.abs(sizes[0] - 44 * sizes[1] / 960) < 0.5, `44pt on a 960pt-wide slide: ${sizes}`);
assert.equal(await f.locator("section.slide").nth(6).evaluate(e => getComputedStyle(e).backgroundColor), "rgb(194, 65, 12)", "a section slide is the accent");
assert.ok(await f.locator('[data-role="picture"] img').first().evaluate(i => i.complete && i.naturalWidth > 0), "a picture is shown");
await shoot("editor-slides-open.png");
await f.locator("p", { hasText: "Time" }).click();
assert.match(await page.locator('[data-redo="open"]').getAttribute("data-tooltip"), /redo this slide/);
await page.locator('[data-redo="open"]').click();
await page.keyboard.press("Enter");
await f.locator('[data-role="title"]', { hasText: "Why now" }).waitFor({ timeout: 3000 });
[[, sent]] = await page.evaluate(() => redos);
assert.deepEqual(sent.element, await page.evaluate(() => ({ theme: DECK.theme, slides: [DECK.slides[1]] })), "the slide is sent with the theme it is drawn in");
// Typing, then a new slide laid out as two columns, a point bulleted and indented.
await f.locator('[data-role="title"]', { hasText: "Talk" }).click();
await page.keyboard.press("End");
await page.keyboard.type(" today");
await page.locator(".art-insert > summary").click();
await page.locator('[data-fmt="slide"]').click();
assert.equal(await f.locator("section.slide").count(), 9);
await page.keyboard.type("Choices");
await page.locator("[data-fmt-layout]").focus();
await page.locator("[data-fmt-layout]").selectOption("two_column");
await f.locator("section.slide").nth(1).locator('[data-role="body"] p').click();
await page.keyboard.type("Paper");
await page.keyboard.press("Tab");
await f.locator("section.slide").nth(1).locator('[data-role="right"] p').click();
await page.keyboard.type("Sheet");
// A box added and dragged by its handle.
await page.locator(".art-insert > summary").click();
await page.locator('[data-fmt="rounded"]').click();
await page.keyboard.type("Note");
const grip = f.locator("section.slide").nth(1).locator(".shape .move");
const g = await grip.boundingBox(), sw = (await f.locator("section.slide").nth(1).boundingBox()).width;
await page.mouse.move(g.x + 6, g.y + 6); await page.mouse.down(); await page.mouse.move(g.x + 6 - sw * 0.2, g.y + 6, { steps: 4 }); await page.mouse.up();
await shoot("editor-slides.png");
await page.locator('[data-art="save"]').click();
[[id, body]] = await writes();
const saved = body.slides.slides;
assert.equal(saved[0].title, "Talk today");
assert.equal(saved[0].notes, "Open warmly", "speaker notes are kept");
assert.equal(saved[1].layout, "two_column", JSON.stringify(saved[1]));
assert.equal(saved[1].title, "Choices");
assert.deepEqual(saved[1].body, [{ runs: [{ text: "Paper" }], bullet: true, level: 1 }], "a point typed and indented");
assert.deepEqual(saved[1].right, [{ runs: [{ text: "Sheet" }], bullet: true }]);
assert.equal(saved[1].shapes?.[0]?.kind, "rounded");
assert.ok(Math.abs(saved[1].shapes[0].x - 15) < 1.5, `the box was dragged 20% left: ${JSON.stringify(saved[1].shapes)}`);
assert.deepEqual(saved[1].shapes[0].body, [{ runs: [{ text: "Note" }] }]);
assert.equal(saved[2].title, "Why now");
assert.deepEqual(saved.slice(3), await page.evaluate(() => DECK.slides.slice(2)), "the rest is untouched");

// Present shows the deck full screen, a slide at a time, as it is in the
// editor; keys go on and back, Escape ends it.
await page.locator('[data-art="present"]').click();
await page.waitForFunction(() => document.querySelector(".slideshow iframe")?.contentDocument?.querySelector("section.slide.on"));
const on = () => page.evaluate(() => [...document.querySelector(".slideshow iframe").contentDocument.querySelectorAll("section.slide")].findIndex(s => s.classList.contains("on")));
assert.equal(await on(), 0, "it starts at the first slide");
await page.keyboard.press("ArrowRight");
assert.equal(await on(), 1);
await page.keyboard.press("End");
assert.equal(await on(), saved.length - 1, "End goes to the last");
await page.keyboard.press("ArrowLeft");
assert.equal(await page.locator(".slideshow-count").textContent(), `${saved.length - 1} / ${saved.length}`);
assert.equal(await page.evaluate(() => document.querySelector(".slideshow iframe").contentDocument.querySelectorAll("[contenteditable]").length), 0, "nothing in it can be edited");
await shoot("slideshow.png");
await page.keyboard.press("Escape");
assert.equal(await page.locator(".slideshow").count(), 0, "Escape ends it");

// On a touchscreen (the owner's Windows laptop) a tap on the bar formats
// the words selected in the page too.
const touch = await browser.newPage({ viewport: { width: 520, height: 900 }, hasTouch: true });
touch.on("pageerror", e => errors.push(String(e)));
await touch.setContent(html);
await touch.evaluate(() => window.open1("doc"));
await touch.waitForFunction(() => document.querySelector("#root iframe.composed")?.contentDocument?.designMode === "on");
const tf = touch.frames().find(x => x !== touch.mainFrame());
assert.equal(await touch.evaluate(() => matchMedia("(pointer: coarse)").matches), true, "the touch page is a coarse pointer, as the owner's laptop is");
const touchBar = await touch.locator(".art-bar").boundingBox();
assert.ok(touchBar && touchBar.height <= 46, `on a touchscreen the bar is still one row, not ${touchBar?.height}px`);
if (process.env.MAGNUS_SHOTS) await touch.screenshot({ path: join(process.env.MAGNUS_SHOTS, "editor-word-touch.png") });
await tf.locator("h1").selectText();
await touch.locator('.art-format [data-fmt="italic"]').tap();
assert.match(await tf.locator("h1").innerHTML(), /<(i|em)>Plan<\/(i|em)>/, "a tap on the bar formats the selected words");
await touch.close();

// The menu holds the rest.
await page.locator(".art-more > summary").click();
assert.equal(await visible('.art-menu [data-art="download"]'), true, "Download is in the menu");

assert.deepEqual(errors, [], "no script errors");
await browser.close();
console.log("artifact editor ok: Word, spreadsheet and presentation edited, redone by element and saved, in a real browser");
