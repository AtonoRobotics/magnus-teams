// The Artifacts page's editing (desktop/ui/artifacts.js), with the app's
// globals stubbed: each save is made on the version the one before it left,
// so a person's own saves never conflict (found in the installed app,
// test.560: the second save in one paragraph came back 409).
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
const here = new URL(".", import.meta.url).pathname;

const writes = [], toasts = [];
let editor = null, version = 1;
const el = () => ({ innerHTML: "", srcdoc: "", listeners: {}, addEventListener(k, f) { this.listeners[k] = f; }, querySelector(s) { return (this.found[s] ??= el()); }, found: {} });
const main = el();
const scope = vm.createContext({
  route() {}, esc: String, enc: encodeURIComponent, toast: m => toasts.push(m), fontCss: () => "", look: () => [], sizeComposedFrame() {},
  ArtifactRender: { documentOf: () => "<p>page</p>" },
  DocEditor: { open: o => { editor = o; } },
  Server: { artifacts: {
    get: async () => ({ artifact: { id: "a1", title: "Plan", version, changed: "2026-12-05T00:00:00Z" }, text: "# Plan" }),
    write: async (id, body) => { writes.push(body); if (body.base !== version) { const e = new Error("changed since"); e.status = 409; throw e; } version += 1; return { id, version, merged: false }; },
  } },
  Date, console, setTimeout, location: { hash: "" },
});
vm.runInContext(readFileSync(`${here}../ui/artifacts.js`, "utf8"), scope, { filename: "artifacts.js" });
const Artifacts = vm.runInContext("Artifacts", scope);

await Artifacts.show(main, "a1");
main.found['[data-art="edit"]'].listeners.click();
await editor.onSave("# Plan\n\nsix");
await editor.onSave("# Plan\n\nsix operations");
assert.deepEqual(writes.map(w => w.base), [1, 2], "the second save is made on the version the first left");
assert.equal(version, 3);
assert.deepEqual(toasts, [], "a save says nothing of its own: the editor says Saved");
await assert.rejects(() => (version = 9, editor.onSave("# Other")), /changed in the same places/, "a conflict is the editor's one message");
console.log("artifacts page ok");
