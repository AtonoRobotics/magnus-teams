// Deleting the open conversation moves on to Home. The sidebar went on
// listing the deleted chat until the next poll, because the move skipped
// the refresh and the sidebar drew the old list.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const read = rel => fs.readFileSync(path.join(ROOT, rel), "utf8");
const indexHtml = read("desktop/ui/index.html");
const scripts = [...indexHtml.matchAll(/<script src="([^"]+)"><\/script>/g)].map(m => m[1]).filter(s => s === "app.js" || s.startsWith("app-"));
/** @type {Function[]} */
const clicks = [];
const noop = () => {};
const mkEl = () => ({ style: { setProperty: noop }, dataset: {}, classList: { add: noop, remove: noop, toggle: noop, contains: () => false }, addEventListener: noop, removeEventListener: noop, querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null, setAttribute: noop, append: noop, remove: noop });
const doc = { readyState: "complete", hidden: false, documentElement: mkEl(), body: mkEl(), head: mkEl(), activeElement: null, querySelector: () => null, querySelectorAll: () => [], getElementById: () => null, createElement: () => mkEl(), addEventListener: (k, f) => { if (k === "click") clicks.push(f); }, removeEventListener: noop, dispatchEvent: noop };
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
Object.assign(ctx, { Tooltips: { install: noop }, wireMarkdown: noop, Compose: { markdownStyles: "" } });
for (const s of scripts) vm.runInContext(read(`desktop/ui/${s}`), ctx, { filename: s });

vm.runInContext(`App.threads = [{ thread: "th_gone", title: "Gone" }, { thread: "th_kept", title: "Kept" }];
  ask = async () => true; toast = () => {}; refresh = async () => {};
  Menus.install = () => {};
  Server.trash = { add: async () => ({}) };
  wireDocument();`, ctx);
const button = { dataset: { trash: "th_gone", then: "#/home", trashLabel: "Delete conversation" }, textContent: "", disabled: false, closest: sel => (sel === "[data-trash]" ? button : null), getAttribute: () => null };
for (const f of clicks) await f({ target: { closest: sel => (sel === "[data-trash]" ? button : null) }, preventDefault: () => {} });
const left = vm.runInContext("App.threads.map(t => t.thread)", ctx);
assert.deepEqual([...left], ["th_kept"], "the deleted conversation is still in the sidebar's list");
console.log("trash-open-chat-check: ok");
