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
  var toasts = [], writes = [], redos = [];
  function route() {} const esc = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const enc = encodeURIComponent, toast = m => toasts.push(m), fontCss = () => "", look = () => [], $ = () => null, copyText = async () => {}, ask = async () => true;
  function sizeComposedFrame(f) { const d = f.contentDocument; if (d && d.body) f.style.height = (d.documentElement.scrollHeight + 4) + "px"; }
  const ArtifactRender = { documentOf: t => "<p>" + t + "</p>" }, RichText = { htmlToMarkdown: h => h }, Magnus = { download: async (p, n) => n };
  const pdfView = () => document.createElement("div"), Panel = { what: null }, drawPanel = () => {}, closePanel = () => {};
  const FILES = {
    doc: { artifact: { id: "doc", title: "Plan", format: "docx", version: 1, changed: "2026-12-07T00:00:00Z" }, word: { blocks: [
      { type: "heading", level: 1, runs: [{ text: "Plan" }] },
      { type: "para", runs: [{ text: "We will build the east wing over a long period of time." }] },
      { type: "item", ordered: false, level: 0, runs: [{ text: "Cost" }] }, { type: "item", ordered: false, level: 0, runs: [{ text: "Time" }] },
      { type: "para", runs: [{ text: "Ends here." }] } ] } },
    book: { artifact: { id: "book", title: "Budget", format: "xlsx", version: 1, changed: "2026-12-07T00:00:00Z" }, sheet: { sheets: [{ name: "Budget", rows: [["Item", "Cost"], ["Rent", "100"], ["Power", "50"], ["Total", ""]] }] } },
    deck: { artifact: { id: "deck", title: "Talk", format: "pptx", version: 1, changed: "2026-12-07T00:00:00Z" }, slides: { slides: [{ layout: "title", title: "Talk", subtitle: "Why" }, { layout: "bullets", title: "Why", items: ["Cost", "Time"] }] } },
  };
  const Server = { artifacts: {
    get: async id => JSON.parse(JSON.stringify(FILES[id])),
    write: async (id, body) => { writes.push([id, body]); return { id, version: 2, merged: false }; },
    version: async () => ({}), remove: async () => {},
    redo: async (id, body) => {
      redos.push([id, body]);
      if (id === "doc") return { element: { blocks: [{ type: "para", runs: [{ text: "We build the east wing " }, { text: "by March.", bold: true }] }] } };
      if (id === "book") return { element: { cell: "=SUM(B2:B3)" } };
      return { element: { slides: [{ layout: "bullets", title: "Why now", items: ["Cost falls", "Time saved", "Fewer errors"] }] } };
    },
  } };`;
const html = `<!doctype html><html><head><meta charset="utf-8"><style>${ui("base.css")}${ui("chat.css")}</style></head>
<style>:root { --bg: #1c1c1e; --surface: #2c2c2e; --fg: #f2f2f7; --muted: #a1a1aa; --line: #3a3a3c; --accent: #0a84ff; }</style>
<body style="margin:0;background:var(--bg);color:var(--fg)"><div id="root" style="width:600px;padding:8px"></div>
<script>${STUBS}</script>${["word-doc.js", "sheet-doc.js", "slide-doc.js", "artifact-format.js", "artifacts.js"].map(f => `<script>${ui(f)}</script>`).join("")}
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
  await page.waitForFunction(() => document.querySelector("#root iframe.composed")?.contentDocument?.designMode === "on", null, { timeout: 5000 });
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
assert.ok(bar && bar.height <= 40, `the bar is one compact row, not ${bar?.height}px`);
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

// A spreadsheet: a cell is typed in and a cell is redone; Save writes its sheets.
await page.evaluate(() => { writes.length = 0; redos.length = 0; });
f = await open("book");
await f.locator("td", { hasText: "Rent" }).click();
await page.keyboard.press("End");
await page.keyboard.type(" and rates");
await f.locator("tbody tr").nth(3).locator("td").nth(1).click();
assert.match(await page.locator('[data-redo="open"]').getAttribute("data-tooltip"), /redo this cell/);
await page.locator('[data-redo="open"]').click();
await page.locator(".art-redo-ask input").fill("the total");
await page.keyboard.press("Enter");
await f.locator("td", { hasText: "=SUM(B2:B3)" }).waitFor({ timeout: 3000 });
[[, sent]] = await page.evaluate(() => redos);
assert.ok(sent.around.includes('column "Cost"') && sent.around.includes('row "Total"'), `the cell is sent with where it is: ${sent.around}`);
await shoot("editor-sheet.png");
await page.locator('[data-art="save"]').click();
[[id, body]] = await writes();
assert.deepEqual(body.sheet.sheets[0].rows, [["Item", "Cost"], ["Rent and rates", "100"], ["Power", "50"], ["Total", "=SUM(B2:B3)"]], JSON.stringify(body));

// A presentation: a slide is redone on its own; Save writes its slides.
await page.evaluate(() => { writes.length = 0; redos.length = 0; });
f = await open("deck");
await f.locator("li", { hasText: "Time" }).click();
assert.match(await page.locator('[data-redo="open"]').getAttribute("data-tooltip"), /redo this slide/);
await page.locator('[data-redo="open"]').click();
await page.keyboard.press("Enter");
await f.locator("h1", { hasText: "Why now" }).waitFor({ timeout: 3000 });
[[, sent]] = await page.evaluate(() => redos);
assert.deepEqual(sent.element, { slides: [{ layout: "bullets", title: "Why", items: ["Cost", "Time"] }] });
await f.locator("h1", { hasText: "Talk" }).click();
await page.keyboard.press("End");
await page.keyboard.type(" today");
await shoot("editor-slides.png");
await page.locator('[data-art="save"]').click();
[[id, body]] = await writes();
assert.deepEqual(body.slides.slides.map(s => [s.title, s.items?.length]), [["Talk today", undefined], ["Why now", 3]], JSON.stringify(body));

// On a touchscreen (the owner's Windows laptop) a tap on the bar formats
// the words selected in the page too.
const touch = await browser.newPage({ viewport: { width: 520, height: 900 }, hasTouch: true });
touch.on("pageerror", e => errors.push(String(e)));
await touch.setContent(html);
await touch.evaluate(() => window.open1("doc"));
await touch.waitForFunction(() => document.querySelector("#root iframe.composed")?.contentDocument?.designMode === "on");
const tf = touch.frames().find(x => x !== touch.mainFrame());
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
