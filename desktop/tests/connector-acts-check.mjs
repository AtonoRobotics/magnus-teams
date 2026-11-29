// An app's page answers its buttons even after the Apps list was shown
// first. Each view's main is a copy of the last one, attributes and all
// (app.js, go), so a mark that said "this root listens" was copied onto a
// root that did not, and Disconnect on Outlook's page did nothing
// (owner, 2026-11-28).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const disconnected = [];
const toasts = [];
const sandbox = {
  esc: s => String(s ?? ""), enc: encodeURIComponent,
  ask: async () => true,
  toast: m => toasts.push(m),
  location: { hash: "#/library/microsoft-outlook" },
  App: { tasks: [] },
  refresh: async () => {},
  $: sel => (sel === "#detail" ? sandbox.detail : null),
  Resources: { read: async () => [] },
  drawPanel: () => {},
  Server: { connectors: { disconnect: async name => { disconnected.push(name); return { at_provider: true }; } } },
};
sandbox.globalThis = sandbox;
vm.runInNewContext(readFileSync(join(here, "../ui/app-library.js"), "utf8") + "\n;globalThis.bindConnectorActs = bindConnectorActs; globalThis.wirePanel = wirePanel; globalThis.toldDisconnected = disconnected;", sandbox);

// A main as the browser keeps it: its attributes, and who listens.
const main = (dataset = {}) => ({
  dataset, listeners: [],
  addEventListener(type, f) { if (type === "click") this.listeners.push(f); },
  contains: () => true,
});
// A click on a button inside it.
const click = async (root, dataset) => {
  const button = { dataset };
  const target = { closest: sel => (sel === "[data-act]" || sel === "button[data-act]" ? button : null) };
  for (const f of root.listeners) await f({ target, preventDefault() {} });
};

const list = main();
sandbox.bindConnectorActs(list);
// go(): the next view's main is cloneNode(false) of the last, which copies
// its data attributes and none of its listeners.
const page = main({ ...list.dataset });
sandbox.bindConnectorActs(page);
await click(page, { act: "disconnect", app: "microsoft-outlook" });
assert.deepEqual(disconnected, ["microsoft-outlook"], "Disconnect on the app's page reached no one");

// A root bound twice still answers once.
sandbox.bindConnectorActs(page);
disconnected.length = 0;
await click(page, { act: "disconnect", app: "microsoft-outlook" });
assert.deepEqual(disconnected, ["microsoft-outlook"], "one click disconnected twice");
assert.equal(toasts.length, 2, `the person was not told each time: ${JSON.stringify(toasts)}`);

// The panel answers an app's buttons once, whichever view it shows: its own
// handler and the Apps page's both answered there, so Disconnect asked
// twice and the second found nothing to end, and Connect opened two sign-ins.
sandbox.detail = main();
sandbox.wirePanel();
sandbox.bindConnectorActs(sandbox.detail);
disconnected.length = 0;
await click(sandbox.detail, { act: "disconnect", app: "microsoft-outlook" });
assert.deepEqual(disconnected, ["microsoft-outlook"], "Disconnect in the panel was answered other than once");

console.log("connector acts check passed");

// Disconnect from a store others here still use: the app stays there, and
// the person is not sent to remove it, which would end the others' too.
toasts.length = 0;
sandbox.toldDisconnected({ at_provider: false, kept_for_others: true, remove_at: null, detail: "others here are still connected to acme.myshopify.com" });
assert.match(toasts[0], /stays in the store for the others/, toasts[0]);
assert.doesNotMatch(toasts[0], /remove Magnus/, "the person was sent to remove Magnus from a store others still use");
