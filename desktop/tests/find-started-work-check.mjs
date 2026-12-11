// Work started away from a conversation can be found, and what Magnus
// delivered opens (decisions/2026-11-30-started-ideas-open-and-pdfs-open.md):
// - starting an idea opens its task, from the task id the server answers
//   with; scheduling one points to Schedules;
// - "Since you were away" with one finished task opens that task;
// - a delivered PDF opens in the file view, from memory, with an Open that
//   hands it to the device's viewer in a browser; every policy lets the
//   app frame it.
import assert from "node:assert/strict";
import { readAppBundle } from "./app-bundle.mjs";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const read = (/** @type {string} */ f) => readFileSync(join(here, f), "utf8");
const app = readAppBundle(), stage = read("../ui/nova-stage.js"), files = read("../ui/app-files.js"), panel = read("../ui/app-panel.js");

// Starting an idea opens its task; scheduling one says where it is.
assert.match(app, /const res = await Server\.inbox\.answer\(id, body\);/, "the server's answer to an idea is not read");
assert.match(app, /await refresh\(\);\s*if \(decision === "accept" && idea && res\?\.task\) location\.hash = `#\/task\/\$\{enc\(res\.task\)\}`;/, "starting an idea does not open its task");
assert.match(app, /else if \(decision === "accept" && idea\) toast\("Scheduled\.", 6000, \{ label: "Open Schedules"/, "scheduling an idea does not point to Schedules");

// One finished task while away: the box opens it.
assert.match(stage, /const only = feed\.ended\?\.length === 1 && !feed\.arrived\?\.length && !feed\.decided\?\.length \? feed\.ended\[0\] : null;/, "the away box does not single out one finished task");
assert.match(stage, /if \(only\) list\.push\(\{ key: "away"[^\n]*open: `task:\$\{only\.task_id\}`, href: `#\/task\/\$\{enc\(only\.task_id\)\}`/, "the away box does not open the one finished task");

// A PDF opens in the file view.
assert.match(panel, /if \(isPdf\(f\.name, f\.media_type\)\) \{ \$\("#fview", el\)\.replaceWith\(pdfView\(f\.name, await Magnus\.dataUrl\(path, PDF_TYPE\)\)\); return; \}/, "the file view does not open a PDF");

/** A document just big enough for pdfView. */
function fakeDocument() {
  const el = (/** @type {string} */ tag) => ({ tag, children: /** @type {any[]} */ ([]), append(/** @type {any[]} */ ...c) { this.children.push(...c); } });
  return { createElement: el, addEventListener() {} };
}
/** @param {"web" | "app"} kind */
function run(kind) {
  /** @type {string[]} */ const revoked = [];
  /** @type {any[]} */ const blobs = [];
  const ctx = {
    document: fakeDocument(), Magnus: { kind }, atob, Uint8Array,
    Blob: class { constructor(/** @type {any[]} */ parts, /** @type {any} */ o) { this.parts = parts; this.type = o.type; blobs.push(this); } },
    URL: { createObjectURL: () => `blob:app/${blobs.length}`, revokeObjectURL: (/** @type {string} */ u) => revoked.push(u) },
  };
  vm.createContext(ctx);
  vm.runInContext(`${files}\nthis.pdfView = pdfView; this.isPdf = isPdf;`, ctx);
  return { ctx: /** @type {any} */ (ctx), revoked, blobs };
}
const web = run("web");
assert.ok(web.ctx.isPdf("report.pdf", "application/octet-stream") && web.ctx.isPdf("report", "application/pdf") && !web.ctx.isPdf("page.html", "text/html"), "a PDF is not known by its type or name");
const html = Buffer.from("<script>alert(1)</script>").toString("base64");
const box = web.ctx.pdfView("Report.pdf", `data:text/html;base64,${html}`);
assert.equal(web.blobs[0].type, "application/pdf", "the bytes are not typed as a PDF whatever they hold");
const [open, frame] = box.children;
assert.ok(open.tag === "a" && open.href === "blob:app/1" && open.target === "_blank" && open.rel === "noopener", "a browser has no Open for the PDF");
assert.ok(frame.tag === "iframe" && frame.src === "blob:app/1" && frame.title === "Report.pdf", "the PDF is not framed");
web.ctx.pdfView("Second.pdf", "data:application/pdf;base64,");
assert.deepEqual(web.revoked, ["blob:app/1"], "the PDF before is still held");
const inApp = run("app").ctx.pdfView("Report.pdf", "data:application/pdf;base64,");
assert.deepEqual(inApp.children.map((/** @type {any} */ c) => c.tag), ["iframe"], "the desktop app shows an Open it cannot follow");

// Every policy lets the app frame what it made in memory.
const frameSrc = (/** @type {string} */ csp) => csp.match(/frame-src ([^;"]*)/)?.[1].split(" ") || [];
for (const [where, text] of [["index.html", read("../ui/index.html")], ["assets.rs", read("../../crates/magnus/src/ui/assets.rs")], ["tauri.conf.json", read("../src-tauri/tauri.conf.json")]]) {
  assert.ok(frameSrc(text).includes("blob:"), `${where} does not let the app frame a PDF`);
}
// The app's own policies let it frame a view on the server's view site,
// whatever that is; the server's page names it exactly (ui::view_host).
for (const [where, text] of [["index.html", read("../ui/index.html")], ["tauri.conf.json", read("../src-tauri/tauri.conf.json")]]) {
  assert.ok(frameSrc(text).includes("https:"), `${where} does not let the app frame a view on its view site`);
}
assert.ok(!frameSrc(read("../../crates/magnus/src/ui/assets.rs")).includes("https:"), "the server's page frames any https page");
console.log("find started work check passed");
