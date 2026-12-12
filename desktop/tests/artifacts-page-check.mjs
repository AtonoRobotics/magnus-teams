// The Artifacts page's editing (desktop/ui/artifacts.js), with the app's
// globals stubbed: each save is made on the version the one before it left,
// so a person's own saves never conflict (found in the installed app,
// test.560: the second save in one paragraph came back 409).
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
const here = new URL(".", import.meta.url).pathname;

const writes = [], toasts = [], downloads = [];
// A Word document's parts as the server sends them: one paragraph here.
const json = x => JSON.parse(JSON.stringify(x));
const W = text => ({ blocks: [{ type: "para", runs: [{ text }] }] });
let version = 1, theirs = false;
// A frame whose page the person types into: its body's HTML is what they see.
const commands = [];
const frameDoc = () => ({ designMode: "off", listeners: {}, addEventListener(k, f) { (this.listeners[k] ??= []).push(f); }, execCommand: (c, _, v) => commands.push([c, v]), getSelection: () => ({ rangeCount: 0 }), body: { innerHTML: "<h1>Plan</h1><p>one</p>", cloneNode() { return { innerHTML: this.innerHTML, textContent: "", querySelectorAll: () => [] }; } } });
const el = () => ({ innerHTML: "", srcdoc: "", hidden: false, style: {}, attrs: {}, setAttribute(k, v) { this.attrs[k] = v; }, getAttribute(k) { return this.attrs[k]; }, removeAttribute(k) { delete this.attrs[k]; }, contentDocument: frameDoc(), listeners: {}, addEventListener(k, f) { this.listeners[k] = f; }, querySelector(s) { return (this.found[s] ??= el()); }, found: {}, after(x) { this.next = x; }, remove() {} });
const main = el();
const scope = vm.createContext({
  route() {}, esc: String, enc: encodeURIComponent, toast: m => toasts.push(m), fontCss: () => "", look: () => [], sizeComposedFrame() {},
  ArtifactRender: { documentOf: () => "<p>page</p>" },
  // The page's words as one paragraph (word-doc-check.mjs checks the real reading).
  WordDoc: { page: () => "<p>page</p>", read: body => W(body.innerHTML.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ").trim()), plain: w => w.blocks.map(b => b.runs.map(r => r.text).join("")).join("\n\n"),
    hex: c => (/^#[0-9a-f]{6}$/i.test(String(c)) ? String(c).toUpperCase() : undefined), inline: runs => runs.map(r => r.text).join(""), SAFE_PICTURE: /^data:image\/(png|jpeg);base64,/ },
  RichText: { htmlToMarkdown: html => html.replace(/<h1>(.*?)<\/h1>/g, "# $1\n\n").replace(/<p>(.*?)<\/p>/g, "$1\n\n").trim() },
  UiSpec: { split: t => /```magnus-ui/.test(t) ? [{ kind: "ui" }] : [{ kind: "text", text: t }] },
  $: () => null, Event: class {}, copyText: async t => { copied.push(t); },
  Server: { artifacts: {
    get: async () => ({ artifact: { id: "a1", title: "Plan", format: "docx", version, changed: "2026-12-05T00:00:00Z" }, word: W(`Plan v${version}`) }),
    write: async (id, body) => {
      writes.push(body);
      // `theirs`: Magnus changed another part since, so a stale base merges.
      if (body.base !== version && !theirs) { const e = new Error("changed since"); e.status = 409; throw e; }
      const merged = body.base !== version;
      version += 1;
      return { id, version, merged };
    },
    remove: async () => {},
    version: async (id, n) => ({ version: n, word: W(`Plan as version ${n}`) }),
  } },
  Magnus: { download: async (path, name) => { downloads.push([path, name]); return `Downloads/${name}`; } },
  Date, console, setTimeout, location: { hash: "" },
  pdfView: (name, dataUrl) => ({ pdf: [name, dataUrl] }),
  Panel: { what: null }, drawPanel: () => { panelDraws += 1; }, closePanel: () => { panelClosed = true; }, ask: async () => true,
});
let panelDraws = 0, panelClosed = false;
const copied = [];
for (const f of ["sheet-doc.js", "slide-doc.js", "slide-edit.js", "artifact-format.js"]) vm.runInContext(readFileSync(`${here}../ui/${f}`, "utf8").replace(/^const (\w+) = /m, "var $1 = "), scope, { filename: f });
// The page's cells as one sheet row (sheet-slide-doc-check.mjs checks the real reading).
const sheetsActed = [];
vm.runInContext("SheetDoc", scope).read = body => ({ sheets: [{ name: "Costs", rows: [body.innerHTML.replace(/<[^>]+>/g, " ").trim().split(/\s+/)] }] });
vm.runInContext("SheetDoc", scope).act = (doc, key) => { sheetsActed.push(key); return key === "row"; };
vm.runInContext(readFileSync(`${here}../ui/artifacts.js`, "utf8"), scope, { filename: "artifacts.js" });
const Artifacts = vm.runInContext("Artifacts", scope);
const click = (root, k) => root.found[`[data-art="${k}"]`].listeners.click();
// The frame's page loaded, as the browser does once it is drawn; and the
// person typing into it.
const open = root => root.found["iframe.composed"].onload();
// A save redraws the page, which loads again before the next typing.
const type = (root, html) => { open(root); const d = root.found["iframe.composed"].contentDocument; d.body.innerHTML = html; for (const f of d.listeners.input || []) f(); };

// A document is open to edit as soon as it is shown, where it is shown,
// not in a window of its own and with no Edit to press first (owner,
// 2026-12-07: "Each element should be editable when opened"); Save shows
// once it changed and writes what the person typed as the Word document's
// parts, which the server saves as a new .docx: never as Markdown (owner,
// 2026-12-06: "Markdown should not be used for any file but a markdown file").
// artifact-editor-check.mjs checks the same in a real browser.
await Artifacts.show(main, "a1");
const page = main.found["iframe.composed"];
assert.equal(scope.DocEditor, undefined, "no separate editor window is used");
assert.ok(!main.innerHTML.includes('data-art="edit"'), "no Edit button");
open(main);
assert.equal(page.contentDocument.designMode, "on", "the page itself is open to edit once shown");
assert.equal(main.found['[data-art="save"]'].hidden, true, "Save shows only once it changed");
type(main, "<h1>Plan</h1><p>six</p>");
assert.equal(main.found['[data-art="save"]'].hidden, false, "Save shows once it changed");
await click(main, "save");
assert.deepEqual(json(writes.at(-1)), { base: 1, word: W("Plan six") }, "the page as typed is saved as the Word document");
type(main, "<h1>Plan</h1><p>six operations</p>");
await click(main, "save");
assert.deepEqual(writes.map(w => w.base), [1, 2], "the second save is made on the version the first left");
// Nothing changed: nothing is written.
await click(main, "save");
assert.equal(writes.length, 2, "an unchanged page is not saved");
// A merged save says so; the next is made on the version it became.
theirs = true; version += 1;
type(main, "<p>seven</p>"); await click(main, "save");
assert.match(toasts.at(-1), /Merged with changes made since, as version 5/);
theirs = false;
type(main, "<p>eight</p>"); await click(main, "save");
assert.deepEqual(writes.slice(-2).map(w => w.base), [3, 5], "the save after a merge is made on the merged version");
// A conflict keeps the person's changes in place, still open to edit.
version = 9;
type(main, "<p>other</p>"); await click(main, "save");
assert.match(toasts.at(-1), /did not land/);
assert.equal(page.contentDocument.designMode, "on", "a conflict leaves the page as they typed it");
// The bar is one compact row (owner, 2026-12-07: "The top nav menu needs
// to be fixed and made more compact"): Download, with the rest, is in its menu.
assert.match(main.innerHTML, /<details class="art-more">.*class="art-item" data-art="download">Download the Word document</s);
await click(main, "download");
assert.deepEqual(downloads, [["/v1/artifacts/a1/file", "plan.docx"]]);
assert.equal(toasts.at(-1), "Saved Downloads/plan.docx");

// From a chat, a document opens in the panel beside it, as a file does
// (owner, 2026-12-06: "same as claude or chat gpt"), with the same actions.
assert.match(Artifacts.cards([{ id: "a1", title: "Plan", version: 2 }]), /data-open="artifact:a1"/, "a chat's card opens the document beside the chat");
const v = await Artifacts.view("a1");
assert.match(v.head, /Plan/);
for (const label of ["Ask Magnus about it", "Print", "Download the Word document", "Download PDF", "Delete"]) assert.ok(v.body.includes(`>${label}<`), `the panel offers ${label}`);
assert.ok(!v.body.includes(">Markdown<"), "a Word document has no Markdown of itself to download");
assert.match(v.body, /<iframe class="composed" sandbox="allow-same-origin"/, "the page is drawn in a frame whose scripts are off");
const side = el();
scope.Panel.what = "artifact:a1";
v.after(side);
assert.equal(side.found["iframe.composed"].srcdoc, "<p>page</p>");
open(side);
assert.equal(side.found["iframe.composed"].contentDocument.designMode, "on", "the panel's document is edited where it is");
type(side, "<p>from the panel</p>");
await click(side, "save");
assert.deepEqual(json(writes.at(-1).word), W("from the panel"));
assert.equal(panelDraws, 1, "a save redraws the panel on the new version");
await click(side, "delete");
assert.ok(panelClosed, "a deleted document leaves the panel");

// Ask Magnus, beside a chat, writes in that chat's box and names the
// document by its title, not its id (owner, 2026-12-06).
const box = { value: "", dispatchEvent() {}, focus() {} };
scope.$ = () => box; scope.location.hash = "#/chat/c1";
click(main, "ask");
assert.equal(box.value, "About the document “Plan”: ");
assert.equal(scope.location.hash, "#/chat/c1", "it stays in the chat");

// Formatting, as a word processor has it (owner, 2026-12-06: "formatting
// and full features like claude"): the bar shows while it is open to edit,
// and each button acts on the page in the frame.
for (const tool of ["Paragraph style", "Bold (Ctrl+B)", "Italic (Ctrl+I)", "Text colour", "Alignment", "Underline (Ctrl+U)", "Highlight the selected words", "Shade the paragraph, as a callout", "Insert a picture", "Bulleted list", "Numbered list", "Link the selected words", "Insert a table", "Insert a divider", "Undo (Ctrl+Z)"]) assert.ok(v.body.includes(`aria-label="${tool}"`), `the formatting bar has ${tool}`);
const fv = await Artifacts.view("a1");
const fsite = el(); fv.after(fsite);
const bar = fsite.found[".art-format"];
assert.equal(bar.hidden, false, "the bar shows");
open(fsite);
const press = k => bar.listeners.click({ target: { closest: () => ({ hasAttribute: () => false, getAttribute: () => k }) } });
fsite.found["iframe.composed"].contentDocument = { ...frameDoc(), execCommand: (c, _, v) => commands.push([c, v]) };
press("bold"); press("insertUnorderedList"); press("justifyCenter"); press("table");
assert.deepEqual(commands.filter(c => c[0] !== "styleWithCSS").slice(-4).map(c => c[0]), ["bold", "insertUnorderedList", "justifyCenter", "insertHTML"]);
assert.match(commands.at(-1)[1], /<table>/);

// Its versions, stepped through and restored, as Claude's are.
const vsite = el();
(await Artifacts.view("a1")).after(vsite);
const now = version;
await click(vsite, "older");
assert.equal(vsite.found["iframe.composed"].srcdoc, "<p>page</p>");
assert.equal(vsite.found["[data-art-shown]"].textContent, `v${now - 1}`);
assert.equal(vsite.found["[data-art-shown]"].attrs["data-tooltip"], `Version ${now - 1} of ${now}`);
assert.equal(vsite.found['[data-art="restore"]'].hidden, false, "an earlier version can be restored");
assert.equal(vsite.found[".art-format"].hidden, true, "and is not open to edit");
await click(vsite, "copy");
assert.equal(copied.at(-1), `Plan as version ${now - 1}`, "Copy takes the version shown");
const writesBefore = writes.length;
await click(vsite, "restore");
assert.equal(writes.length, writesBefore + 1);
assert.deepEqual(json(writes.at(-1).word), W(`Plan as version ${now - 1}`), "Restore writes it as the newest");
assert.match(toasts.at(-1), new RegExp(`Version ${now - 1} restored`));

// A spreadsheet is drawn from its sheets, edited with its own bar (rows,
// columns, sheets) and saved as its sheets, which the server saves as a new
// .xlsx; it downloads as the .xlsx it is (owner, 2026-12-06: "do
// spreadsheets, slides, and all artifacts the same way").
scope.Server.artifacts.get = async () => ({ artifact: { id: "a4", title: "Budget", format: "xlsx", version, changed: "2026-12-05T00:00:00Z" }, sheet: { sheets: [{ name: "Costs", rows: [["Item", "Cost"]] }] } });
const xl = el();
const xv = await Artifacts.view("a4");
xv.after(xl);
assert.ok(xv.body.includes('aria-label="Insert rows below the picked ones"') && xv.body.includes('aria-label="Add a sheet"') && xv.body.includes('aria-label="Number format"') && !xv.body.includes("Paragraph style"), "a spreadsheet's bar is its own");
assert.ok(xv.body.includes("Download the spreadsheet"));
open(xl);
const xbar = xl.found[".art-format"];
const xpress = k => xbar.listeners.click({ target: { closest: () => ({ hasAttribute: () => false, getAttribute: () => k }) } });
const before = commands.length;
xpress("row"); xpress("undo");
assert.deepEqual(sheetsActed, ["row", "undo"], "the sheet's own tools act on its page");
assert.deepEqual(commands.slice(before).map(c => c[0]).filter(c => c !== "styleWithCSS"), ["undo"], "a tool it does not own falls to the page's commands");
type(xl, "<td>Item</td><td>Price</td>");
await click(xl, "save");
assert.deepEqual(json(writes.at(-1)), { base: version - 1, sheet: { sheets: [{ name: "Costs", rows: [["Item", "Price"]] }] } }, "saved as the spreadsheet's sheets, never as Markdown");
await click(xl, "download");
assert.deepEqual(downloads.at(-1), ["/v1/artifacts/a4/file", "budget.xlsx"]);

// A presentation, the same: its own bar, saved as its slides, a .pptx.
scope.Server.artifacts.get = async () => ({ artifact: { id: "a5", title: "Pilot", format: "pptx", version, changed: "2026-12-05T00:00:00Z" }, slides: { slides: [{ layout: "title", title: "Pilot" }] } });
const pv = await Artifacts.view("a5");
assert.ok(pv.body.includes('aria-label="Add a slide after this one"') && pv.body.includes("Download the presentation"));
const pp = el(); pv.after(pp);
await click(pp, "download");
assert.deepEqual(downloads.at(-1), ["/v1/artifacts/a5/file", "pilot.pptx"]);

// A Markdown file is its text: edited and saved as Markdown, downloaded as
// the .md it is, and its bar has no underline, which Markdown cannot keep.
scope.Server.artifacts.get = async () => ({ artifact: { id: "a3", title: "Notes", format: "md", version, changed: "2026-12-05T00:00:00Z" }, text: "# Notes" });
const md = el();
const mv = await Artifacts.view("a3");
mv.after(md);
assert.ok(!mv.body.includes("Underline") && mv.body.includes("Download the Markdown file"));
open(md);
type(md, "<h1>Notes</h1><p>x</p>");
await click(md, "save");
assert.deepEqual(json(writes.at(-1)), { base: version - 1, text: "# Notes\n\nx" });
await click(md, "download");
assert.deepEqual(downloads.at(-1), ["/v1/artifacts/a3/file", "notes.md"]);

// A Markdown file with charts or data blocks is edited as its text, in place.
scope.Server.artifacts.get = async () => ({ artifact: { id: "a2", title: "Chart", format: "md", version, changed: "2026-12-05T00:00:00Z" }, text: "# Chart\n```magnus-ui\n{}\n```" });
const withBlocks = el();
(await Artifacts.view("a2")).after(withBlocks);
click(withBlocks, "source");
assert.equal(withBlocks.found["textarea.art-source"].hidden, false, "its text shows in place of the page");
assert.match(withBlocks.found["textarea.art-source"].value, /magnus-ui/);
// Files Magnus made that the app shows as they are (owner, 2026-12-06:
// "The artifacts being created are word, excel, power point, pdf, and the
// other artifacts that claude can create"): a PDF in the PDF viewer, a web
// page as written, never drawn as Markdown, a CSV table as a grid. Magnus
// changes them, so there is no formatting bar.
scope.Server.artifacts.get = async () => ({ artifact: { id: "a6", title: "Route map", format: "pdf", version, changed: "2026-12-05T00:00:00Z" }, file: "JVBERi0=", media_type: "application/pdf" });
const pdfView = await Artifacts.view("a6");
const pdfRoot = el(); pdfView.after(pdfRoot);
assert.ok(!pdfView.body.includes("art-format") && !pdfView.body.includes('data-art="print"') && !pdfView.body.includes('data-art="copy"'), "a PDF is shown, not edited here");
const pdfFrame = pdfRoot.found["iframe.composed"];
assert.deepEqual(json(pdfFrame.next.pdf), ["Route map.pdf", "data:application/pdf;base64,JVBERi0="], "drawn by the app's PDF viewer");
assert.equal(pdfFrame.hidden, true);
await click(pdfRoot, "download");
assert.deepEqual(downloads.at(-1), ["/v1/artifacts/a6/file", "route-map.pdf"]);
// A PDF Magnus wrote keeps its document: it is drawn and edited as that,
// and saved as its blocks, which Magnus writes into a new PDF.
scope.Server.artifacts.get = async () => ({ artifact: { id: "a9", title: "Route sheet", format: "pdf", version, changed: "2026-12-05T00:00:00Z" }, pdf: W("Route sheet") });
const madeView = await Artifacts.view("a9");
const madeRoot = el(); madeView.after(madeRoot);
assert.ok(madeView.body.includes("art-format"), "a PDF Magnus wrote is edited in place");
open(madeRoot);
type(madeRoot, "<p>Route sheet, day 2</p>");
await click(madeRoot, "save");
assert.deepEqual(json(writes.at(-1)), { base: version - 1, pdf: W("Route sheet, day 2") }, "saved as its document's blocks");
scope.Server.artifacts.get = async () => ({ artifact: { id: "a7", title: "Launch page", format: "html", version, changed: "2026-12-05T00:00:00Z" }, text: "<!doctype html><h1># Not a heading</h1>" });
const htmlRoot = el(); (await Artifacts.view("a7")).after(htmlRoot);
assert.equal(
  htmlRoot.found["iframe.composed"].srcdoc,
  `<!doctype html><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:"><h1># Not a heading</h1>`,
  "a web page is the page as written, with inert CSP enforced",
);
scope.Server.artifacts.get = async () => ({ artifact: { id: "a8", title: "Loads", format: "csv", version, changed: "2026-12-05T00:00:00Z" }, text: 'Route,Cost\n"Reno, NV",1200\n' });
const csvRoot = el(); (await Artifacts.view("a8")).after(csvRoot);
assert.match(csvRoot.found["iframe.composed"].srcdoc, /data-v="Reno, NV"[^>]*>Reno, NV<\/td><td data-r="1" data-c="1" data-v="1200"[^>]*>1200<\/td>/, "a CSV table is a grid, quoted commas kept");
console.log("artifacts page ok");
