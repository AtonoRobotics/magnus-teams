// NovaCore unified 9-state engine and shared clock checks
// (decisions/2026-11-22-aurora-unified-state-and-contrast.md).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const code = readFileSync(join(here, "../ui/nova-core.js"), "utf8");
const index = readFileSync(join(here, "../ui/index.html"), "utf8");
const assets = readFileSync(join(here, "../../crates/magnus/src/ui/assets.rs"), "utf8");

const corePos = index.indexOf('<script src="nova-core.js"></script>');
assert.ok(corePos >= 0, "index.html loads nova-core.js");
for (const dep of ["nova.js", "nova-avatar.js", "nova-orb.js", "nova-say.js", "nova-compact.js", "nova-alerts.js"]) {
  const pos = index.indexOf(`<script src="${dep}"></script>`);
  assert.ok(pos > corePos, `index.html loads nova-core.js before ${dep}`);
}
assert.ok(assets.includes('"nova-core.js"'), "assets.rs embeds nova-core.js");

/** An entry as the page gives it to NovaCore. @param {{ attrs: Record<string, string>, live: boolean, steps: boolean, bad: boolean }} e */
const entryEl = e => ({
  getAttribute: (/** @type {string} */ a) => e.attrs[a] ?? null,
  querySelector: (/** @type {string} */ sel) => (sel === "[data-live]" ? e.live : sel === "[data-step-state]" ? e.steps : sel === ".msg > .bad" ? e.bad : false) || null,
});

function makeHarness({ style = "nova", motion = "full" } = {}) {
  let nowMs = 10_000;
  /** @type {Set<string>} */
  let activeSelectors = new Set();
  /** The thread's entries, as the chat draws them: a turn at work has a slot for its words (live), and steps once it has done something; one that failed shows a problem (bad).
   * @type {Array<{ attrs: Record<string, string>, live: boolean, steps: boolean, bad: boolean }>} */
  let entries = [];
  let hidden = false;
  let rafQueue = [];
  let nextTimerId = 1;
  const timers = new Map();
  const docListeners = new Map();
  const winListeners = new Map();

  const documentElement = { dataset: { style, motion } };
  const document = {
    documentElement,
    body: { id: "body" },
    get hidden() { return hidden; },
    querySelector(sel) {
      for (const s of activeSelectors) {
        if (sel.includes(s)) return { selector: s };
      }
      return null;
    },
    querySelectorAll(sel) {
      if (sel === '.entry[data-entry][data-kind="turn"]') return entries.filter(e => e.attrs["data-kind"] === "turn").map(entryEl);
      if (sel === ".entry[data-entry]") return entries.map(entryEl);
      return [];
    },
    addEventListener(type, fn) {
      if (!docListeners.has(type)) docListeners.set(type, []);
      docListeners.get(type).push(fn);
    },
  };
  const windowObj = {
    setTimeout(fn, ms) { const id = nextTimerId++; timers.set(id, { fn, at: nowMs + ms }); return id; },
    clearTimeout(id) { timers.delete(id); },
    addEventListener(type, fn) {
      if (!winListeners.has(type)) winListeners.set(type, []);
      winListeners.get(type).push(fn);
    },
  };
  class FakeMutationObserver {
    constructor(cb) { this.cb = cb; }
    observe() {}
    disconnect() {}
  }
  class FakeElement {}
  const DateProxy = Object.assign(function FakeDate() { return new Date(nowMs); }, { now: () => nowMs });
  const ctx = {
    document,
    window: windowObj,
    globalThis: null,
    Theme: { stage: s => s === "nova" },
    Date: DateProxy,
    performance: { now: () => nowMs },
    requestAnimationFrame: fn => { rafQueue.push(fn); return rafQueue.length; },
    cancelAnimationFrame: () => { rafQueue = []; },
    clearTimeout: id => windowObj.clearTimeout(id),
    MutationObserver: FakeMutationObserver,
    Element: FakeElement,
    WeakMap,
    Set,
    Math,
  };
  ctx.globalThis = ctx;
  vm.createContext(ctx);
  vm.runInContext(code, ctx);
  return {
    core: ctx.NovaCore,
    documentElement,
    setSelectors: list => { activeSelectors = new Set(list); },
    setEntries: list => {
      entries = list.map(e => ({ attrs: { "data-entry": e.id, "data-kind": e.kind }, live: !!e.live, steps: !!e.steps, bad: !!e.bad }));
    },
    advance(ms) {
      nowMs += ms;
      for (const [id, t] of [...timers.entries()]) {
        if (t.at <= nowMs) { timers.delete(id); t.fn(); }
      }
    },
    setHidden(v) {
      hidden = v;
      for (const fn of docListeners.get("visibilitychange") || []) fn();
    },
    fireTheme() {
      for (const fn of winListeners.get("magnus-theme") || []) fn();
    },
    tickFrame() {
      const q = rafQueue.splice(0);
      nowMs += 16;
      for (const fn of q) fn(nowMs);
    },
    pendingFrames: () => rafQueue.length,
  };
}

// 1. All 9 canonical states and BASE_OF mapping, including stage-tile/stage-decision waiting regression.
{
  const h = makeHarness();
  const seen = [];
  h.core.onState((s, b) => seen.push([s, b]));

  assert.equal(h.core.refreshState(), "ready");
  assert.equal(h.documentElement.dataset.novaAvatarState, "ready");
  assert.equal(h.documentElement.dataset.novaState, "idle");

  // Regression: .stage-tile[data-tone="needs"] and .stage-decision must put Nova in waiting/needs.
  h.setSelectors(['.stage-tile[data-tone="needs"]']);
  assert.equal(h.core.refreshState(), "waiting");
  assert.equal(h.documentElement.dataset.novaState, "needs");

  h.setSelectors([".stage-decision"]);
  assert.equal(h.core.refreshState(), "waiting");

  h.setSelectors(['.detail-body[data-panel="needs"] .ask-answers']);
  assert.equal(h.core.refreshState(), "waiting");

  h.setSelectors(['.voice-in[aria-pressed="true"]']);
  assert.equal(h.core.refreshState(), "listening");
  assert.equal(h.documentElement.dataset.novaState, "listening");

  h.setSelectors([".screen.held"]);
  assert.equal(h.core.refreshState(), "control");
  assert.equal(h.documentElement.dataset.novaState, "takeover");

  // Thinking: an answer at work with nothing done yet.
  h.setSelectors([]);
  h.setEntries([{ id: "a:t1", kind: "turn", live: true }]);
  assert.equal(h.core.refreshState(), "thinking");
  assert.equal(h.documentElement.dataset.novaState, "thinking");

  // Working: it has steps.
  h.setEntries([{ id: "a:t1", kind: "turn", live: true, steps: true }]);
  assert.equal(h.core.refreshState(), "working");
  assert.equal(h.documentElement.dataset.novaState, "executing");

  // Done hold & auto-decay back to ready: the turn became its answer.
  h.setEntries([{ id: "a:t1", kind: "answer" }]);
  assert.equal(h.core.refreshState(), "done");
  assert.equal(h.documentElement.dataset.novaAvatarState, "done");
  h.advance(4100);
  assert.equal(h.core.state, "ready", "done decays back to ready after 4s");

  // An answer already in when first seen is ready, not done.
  h.setEntries([{ id: "a:t1", kind: "answer" }, { id: "a:t2", kind: "answer" }]);
  assert.equal(h.core.refreshState(), "ready");

  // Failed hold & auto-decay back to ready: the turn shows a problem.
  h.setEntries([{ id: "a:t3", kind: "turn", live: true, steps: true }]);
  assert.equal(h.core.refreshState(), "working");
  h.setEntries([{ id: "a:t3", kind: "turn", bad: true }]);
  assert.equal(h.core.refreshState(), "failed");
  h.advance(4100);
  assert.equal(h.core.state, "failed", "failed still holds at 4.1s");
  h.advance(4100);
  assert.equal(h.core.state, "ready", "failed decays back to ready after 8s");

  // Planning is the store's (ui-store-check.mjs): a plan is not in the page.
  assert.ok(seen.some(([s, b]) => s === "waiting" && b === "needs"));
  assert.ok(seen.some(([s, b]) => s === "listening" && b === "listening"));
  assert.ok(seen.some(([s, b]) => s === "control" && b === "takeover"));
  assert.ok(seen.some(([s, b]) => s === "working" && b === "executing"));
  assert.ok(seen.some(([s, b]) => s === "done" && b === "idle"));
  assert.ok(seen.some(([s, b]) => s === "failed" && b === "idle"));
}

// 2. Shared rAF clock pauses when hidden and draws once when motion is reduced.
{
  const h = makeHarness({ style: "nova", motion: "full" });
  let frames = 0;
  const off = h.core.onFrame(() => { frames++; });
  assert.equal(h.pendingFrames(), 1);
  h.tickFrame();
  assert.equal(frames, 1);
  h.setHidden(true);
  assert.equal(h.pendingFrames(), 0, "clock pauses when tab is hidden");
  h.setHidden(false);
  assert.equal(h.pendingFrames(), 1, "clock resumes when tab returns");
  off();
  assert.equal(h.pendingFrames(), 0, "clock stops when last listener unsubscribes");
}

// 3. Reduced motion draws a single frame and schedules no loop.
{
  const h = makeHarness({ style: "nova", motion: "reduced" });
  let frames = 0;
  h.core.onFrame(() => { frames++; });
  assert.equal(frames, 1, "reduced motion draws one still frame immediately");
  assert.equal(h.pendingFrames(), 0, "reduced motion schedules no animation loop");
}

// 4. Switching away from Nova clears data-nova-state and data-nova-avatar-state.
{
  const h = makeHarness({ style: "nova", motion: "full" });
  h.core.refreshState();
  assert.equal(h.documentElement.dataset.novaAvatarState, "ready");
  h.documentElement.dataset.style = "classic";
  h.fireTheme();
  assert.equal(h.documentElement.dataset.novaAvatarState, undefined);
  assert.equal(h.documentElement.dataset.novaState, undefined);
}

console.log("nova core check passed");
