// The Artifacts page's editing (desktop/ui/artifacts.js), with the app's
// globals stubbed: each save is made on the version the one before it left,
// so a person's own saves never conflict (found in the installed app,
// test.560: the second save in one paragraph came back 409).
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
const here = new URL(".", import.meta.url).pathname;

const writes = [], toasts = [], downloads = [];
let editor = null, version = 1, theirs = false;
const el = () => ({ innerHTML: "", srcdoc: "", listeners: {}, addEventListener(k, f) { this.listeners[k] = f; }, querySelector(s) { return (this.found[s] ??= el()); }, found: {} });
const main = el();
const scope = vm.createContext({
  route() {}, esc: String, enc: encodeURIComponent, toast: m => toasts.push(m), fontCss: () => "", look: () => [], sizeComposedFrame() {},
  ArtifactRender: { documentOf: () => "<p>page</p>" },
  DocEditor: { open: o => { editor = o; } },
  Server: { artifacts: {
    get: async () => ({ artifact: { id: "a1", title: "Plan", version, changed: "2026-12-05T00:00:00Z" }, text: `# Plan v${version}` }),
    write: async (id, body) => {
      writes.push(body);
      // `theirs`: Magnus changed another part since, so a stale base merges.
      if (body.base !== version && !theirs) { const e = new Error("changed since"); e.status = 409; throw e; }
      const merged = body.base !== version;
      version += 1;
      return { id, version, merged };
    },
    remove: async () => {},
  } },
  Magnus: { download: async (path, name) => { downloads.push([path, name]); return `Downloads/${name}`; } },
  Date, console, setTimeout, location: { hash: "" },
  Panel: { what: null }, drawPanel: () => { panelDraws += 1; }, closePanel: () => { panelClosed = true; }, ask: async () => true,
});
let panelDraws = 0, panelClosed = false;
vm.runInContext(readFileSync(`${here}../ui/artifacts.js`, "utf8"), scope, { filename: "artifacts.js" });
const Artifacts = vm.runInContext("Artifacts", scope);

await Artifacts.show(main, "a1");
main.found['[data-art="edit"]'].listeners.click();
await editor.onSave("# Plan\n\nsix");
await editor.onSave("# Plan\n\nsix operations");
assert.deepEqual(writes.map(w => w.base), [1, 2], "the second save is made on the version the first left");
assert.equal(version, 3);
assert.deepEqual(toasts, [], "a save says nothing of its own: the editor says Saved");
// A merged save: the editor shows the merged text and the next save is made
// on the version it became, so it does not conflict with the person's own.
theirs = true; version += 1;
assert.equal(await editor.onSave("# Plan\n\nseven"), "# Plan v5", "the editor shows what the merge made");
theirs = false;
assert.equal(await editor.onSave("# Plan\n\neight"), undefined);
assert.deepEqual(writes.slice(-2).map(w => w.base), [3, 5], "the save after a merge is made on the merged version");
await assert.rejects(() => (version = 9, editor.onSave("# Other")), /did not land/, "a conflict is the editor's one message");
// The Word file is made on the server and saved where downloads go.
assert.match(main.innerHTML, /Download Word/);
await main.found['[data-art="docx"]'].listeners.click();
assert.deepEqual(downloads, [["/v1/artifacts/a1/docx", "plan.docx"]]);
assert.equal(toasts.at(-1), "Saved Downloads/plan.docx");

// From a chat, a document opens in the panel beside it, as a file does
// (owner, 2026-12-06: "same as claude or chat gpt"), with the same actions.
assert.match(Artifacts.cards([{ id: "a1", title: "Plan", version: 2 }]), /data-open="artifact:a1"/, "a chat's card opens the document beside the chat");
const v = await Artifacts.view("a1");
assert.match(v.head, /Plan/);
for (const label of ["Edit", "Ask Magnus", "Print or save as PDF", "Download Word", "Download Markdown", "Delete"]) assert.ok(v.body.includes(`>${label}<`), `the panel offers ${label}`);
assert.match(v.body, /<iframe class="composed" sandbox="allow-same-origin"/, "the page is drawn in a frame whose scripts are off");
const side = el();
scope.Panel.what = "artifact:a1";
v.after(side);
assert.equal(side.found["iframe.composed"].srcdoc, "<p>page</p>");
side.found['[data-art="edit"]'].listeners.click();
await editor.onSave("# Plan\n\nfrom the panel");
assert.equal(panelDraws, 1, "a save redraws the panel on the new version");
await side.found['[data-art="delete"]'].listeners.click();
assert.ok(panelClosed, "a deleted document leaves the panel");
console.log("artifacts page ok");
