// A paused answer in the chat offers Stop, so its chat can be ended and go
// to the trash (decisions/2026-12-05-dismissing-a-stop-ends-the-run.md);
// a working one leaves Stop to the composer.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const read = rel => fs.readFileSync(path.join(ROOT, rel), "utf8");
const indexHtml = read("desktop/ui/index.html");
const scripts = [...indexHtml.matchAll(/<script src="([^"]+)"><\/script>/g)].map(m => m[1])
  .filter(s => s === "app.js" || s.startsWith("app-") || s === "evidence.js");
const noop = () => {};
const mkEl = () => ({ style: { setProperty: noop }, dataset: {}, classList: { add: noop, remove: noop, toggle: noop, contains: () => false }, addEventListener: noop, removeEventListener: noop, querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null, setAttribute: noop, append: noop, remove: noop });
const doc = { readyState: "complete", hidden: false, documentElement: mkEl(), body: mkEl(), head: mkEl(), activeElement: null, querySelector: () => null, querySelectorAll: () => [], getElementById: () => null, createElement: () => mkEl(), addEventListener: noop, removeEventListener: noop, dispatchEvent: noop };
const ctx = vm.createContext({
  window: null, document: doc, navigator: { clipboard: {} },
  location: { hash: "#/home", origin: "http://localhost", pathname: "/", protocol: "http:", host: "localhost", replace: noop, reload: noop },
  localStorage: { getItem: () => null, setItem: noop, removeItem: noop },
  sessionStorage: { getItem: () => null, setItem: noop, removeItem: noop },
  addEventListener: noop, removeEventListener: noop, dispatchEvent: noop,
  setTimeout: () => 1, clearTimeout: noop, setInterval: () => 1, clearInterval: noop,
  requestAnimationFrame: () => 1, cancelAnimationFrame: noop, queueMicrotask: noop,
  CustomEvent: class { constructor(t, o) { this.type = t; this.detail = o?.detail; } },
  Event: class { constructor(t) { this.type = t; } },
  URLSearchParams, Date, Map, Set, WeakMap, WeakSet, Promise, JSON, Math, RegExp, Object, Array, Number, String, Boolean, Error,
  MutationObserver: class { observe() {} disconnect() {} },
  ResizeObserver: class { observe() {} disconnect() {} },
  CSS: { escape: s => String(s) },
  Magnus: { kind: "web", restore: async () => null, updateState: async () => null, onUpdateReady: noop, systemLook: async () => ({}) },
  Server: { chat: {}, inbox: {}, tasks: {}, schedules: {}, projects: {}, connectors: {}, workspaces: {}, computers: {}, models: {}, preferences: {}, version: async () => ({}), staged: {}, briefing: async () => null, homeOpened: async () => null, spend: {}, memory: {}, rules: {}, outsideAgents: {}, local: {}, admin: {}, stops: {} },
  Theme: { STYLES: [["nova", "Nova"], ["classic", "Classic"]], DEFAULTS: { style: "nova" }, active: () => "nova", get: () => ({ id: "nova", features: {} }), has: () => false, stage: () => true, prefs: () => ({ style: "nova" }), os: () => ({}), effective: () => ({ style: "nova", mode: "dark" }), scope: noop, set: noop, LAYOUT_BOUNDS: { autoOpenMinWidthPx: 1200, panelMinWidthPx: 300, panelMaxWidthPx: 560, panelDefaultWidthPx: 360 } },
  Notices: { show: noop, poll: async () => {}, syncInbox: () => false, setSystem: noop, systemOn: () => false },
  UIStore: { get: () => ({}), patch: noop, setTask: noop, setTasks: noop, subscribe: () => noop, hasState: () => false, derivePhase: () => "ready" },
  NovaCore: { onDom: noop, onState: noop, onMain: noop, onFrame: noop },
  NovaBoxes: { scope: noop },
  NovaStage: { refresh: async () => {} },
  NovaPages: { showBriefing: noop },
  MobileApprove: { show: noop },
  Projects: { showList: noop, show: noop },
  Discover: { show: noop },
  ExploreIdeas: { open: () => [], isNotice: () => false, isIdea: () => false },
  ConnectWeb: { finish: async () => {} },
  AdminState: { standing: null },
  console,
});
ctx.window = ctx;
ctx.globalThis = ctx;
for (const s of scripts) vm.runInContext(read(`desktop/ui/${s}`), ctx, { filename: s });

const draw = e => vm.runInContext(`entry(${JSON.stringify(e)})`, ctx);
const paused = draw({ kind: "turn", task_id: "t_doc", status: "suspended", steps: [] });
assert.match(paused, /data-task-act="cancel" data-task="t_doc"/, "a paused answer offers no Stop");
const working = draw({ kind: "turn", task_id: "t_now", status: "running", steps: [] });
assert.doesNotMatch(working, /data-task-act/, "a working answer draws its own Stop beside the composer's");

console.log("paused-turn-stop-check: ok");
