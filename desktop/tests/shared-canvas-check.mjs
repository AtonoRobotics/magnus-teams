// A shared conversation's side views in the Canvas (shared-canvas.js):
// SharedCanvas.view() renders Project settings (people + shared apps), Search,
// and Activity natively in the single Canvas (#detail), while Files, Knowledge,
// and Instructions live on Shared Project Home (#/shared/:ws).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const home = {
  id: "ws1",
  name: "Launch Q4",
  role: "owner",
  me: "bob",
  me_name: "Bob",
  agent: { id: "agent:me", name: "My Magnus", mention: "Magnus" },
  members: [
    { id: "bob", name: "Bob", role: "owner", online: true },
    { id: "alice", name: "Alice", role: "member", online: true },
  ],
  channels: [
    { id: "c1", name: "general", project: null, mode: "mentions", notify: "all", unread: 0, mentions: 0, direct: null },
  ],
  projects: [],
  apps: [],
};

const ctx = {
  UI: {},
  PANEL_TITLES: {},
  PANELS: {},
  Panel: { what: null },
  App: { me: { id: "bob", name: "Bob" }, shared: { ws: "ws1", channel: "c1", project: null, home } },
  route: () => {},
  esc,
  enc: encodeURIComponent,
  firstLine: s => String(s || "").split("\n")[0],
  when: () => "now",
  kb: n => `${Math.round(n / 1024)} KB`,
  icon: k => `<svg data-ic="${k}"></svg>`,
  $: () => null,
  $$: () => [],
  paint: () => true,
  toast: () => {},
  ask: async () => true,
  askText: async () => "fix",
  Compose: { markdown: s => esc(s), maskedText: s => esc(s) },
  Magnus: { kind: "web" },
  Server: {
    workspaces: {
      capabilities: async () => [{ id: "alice", name: "Alice", apps: [{ name: "linear", title: "Linear" }] }],
      people: async () => [{ id: "carol", name: "Carol" }],
      search: async (_ws, q) => ({
        messages: [{ channel: "c1", channel_name: "general", id: "m1", thread: null, sender: "alice", text: `Found ${q}` }],
        files: [{ name: "brief.pdf", by: "bob" }],
        knowledge: [{ id: "k1", kind: "decision", statement: "Launch Tuesday" }],
      }),
      activity: async () => ({
        mentions: [{ channel: "c1", channel_name: "general", sender: "alice", text: "@Bob ready?", at: "2026-11-29T00:00:00Z" }],
        replies: [],
      }),
    },
  },
  document: { addEventListener: () => {} },
  location: { hash: "#/shared/ws1/c/c1", origin: "https://server" },
  setTimeout,
  clearTimeout,
  console,
};
ctx.globalThis = ctx;
vm.createContext(ctx);
for (const f of ["side-panel.js", "user-avatar.js", "coedit.js", "shared.js", "shared-chat.js", "shared-knowledge.js", "shared-people.js", "shared-apps.js", "shared-command.js", "shared-canvas.js"]) {
  vm.runInContext(readFileSync(join(here, "../ui", f), "utf8"), ctx, { filename: f });
}
vm.runInContext("globalThis.__x = { Shared, PANELS };", ctx);
const { Shared, PANELS } = /** @type {any} */ (ctx.__x);
Shared.home = home;
Shared.ws = "ws1";

assert.equal(typeof PANELS.shared, "function", "PANELS.shared is registered");

const vSettings = await PANELS.shared("settings");
assert.match(vSettings.head, /Project settings/);
assert.match(vSettings.body, /data-people-input/);
assert.match(vSettings.body, /data-quick-add="carol"/);
assert.match(vSettings.body, /data-invite-link/);
assert.match(vSettings.body, /Linear/);
assert.match(vSettings.body, /Danger zone/);
assert.doesNotMatch(vSettings.body, /data-shared-limit|data-role/, "retired Shared Spend or role dropdowns leaked into Project settings");

const vSearch = await PANELS.shared("search:launch");
assert.match(vSearch.head, /Search: launch/);
assert.match(vSearch.body, /Found launch/);
assert.match(vSearch.body, /brief\.pdf/);
assert.match(vSearch.body, /Launch Tuesday/);

const vActivity = await PANELS.shared("activity");
assert.match(vActivity.head, /Activity/);
assert.match(vActivity.body, /Alice/);
assert.match(vActivity.body, /@Bob ready\?/);

console.log("shared canvas check passed");
