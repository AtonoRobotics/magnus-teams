// The line above the composer speaks for its own conversation
// (decisions/2026-11-28-ui-without-ceremony.md). It read the whole app's
// state, so with a task running anywhere it said "Working across your
// apps…" under a conversation whose answer was in (installed app, test.427:
// "pong", answered in 3s). Work elsewhere has its own card and tile.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../ui/nova-say.js"), "utf8");

/** A small element: its classes, attributes, text and children, matched by simple selectors. */
const el = (/** @type {string} */ cls, /** @type {Record<string, string>} */ attrs = {}, /** @type {any[]} */ kids = [], text = "") => ({
  cls: new Set(cls.split(" ").filter(Boolean)), attrs, kids, textContent: text,
  dataset: Object.fromEntries(Object.entries(attrs).filter(([k]) => k.startsWith("data-")).map(([k, v]) => [k.slice(5).replace(/-(.)/g, (_, c) => c.toUpperCase()), v])),
  hasAttribute: function (/** @type {string} */ a) { return a in this.attrs; },
  querySelector: function (/** @type {string} */ s) { return all(this.kids).find(k => matches(k, s)) || null; },
  querySelectorAll: function (/** @type {string} */ s) { return all(this.kids).filter(k => matches(k, s)); },
});
/** @param {any[]} kids @returns {any[]} every element under, in order */
const all = kids => kids.flatMap(k => [k, ...all(k.kids)]);
/** @param {string} s */
const split = s => { const out = []; let d = 0, cur = ""; for (const c of s) { if (c === "(") d++; if (c === ")") d--; if (c === "," && !d) { out.push(cur.trim()); cur = ""; } else cur += c; } if (cur.trim()) out.push(cur.trim()); return out; };
/** @param {any} e @param {string} sel @returns {boolean} */
const matches = (e, sel) => split(sel).some(one => {
  let rest = one;
  while (rest) {
    let m;
    if ((m = /^\.([\w-]+)/.exec(rest))) { if (!e.cls.has(m[1])) return false; }
    else if ((m = /^\[([\w-]+)="([^"]*)"\]/.exec(rest))) { if (e.attrs[m[1]] !== m[2]) return false; }
    else if ((m = /^\[([\w-]+)\]/.exec(rest))) { if (!(m[1] in e.attrs)) return false; }
    else if ((m = /^:is\(((?:[^()]|\([^()]*\))*)\)/.exec(rest))) { if (!matches(e, m[1])) return false; }
    else throw new Error(`selector not understood: ${rest}`);
    rest = rest.slice(m[0].length);
  }
  return true;
});
const node = (/** @type {any[]} */ kids) => el("thread", {}, kids);

let thread = node([]);
const root = { dataset: /** @type {Record<string, string>} */ ({}) };
const document = { readyState: "loading", documentElement: root, addEventListener() {}, getElementById: (/** @type {string} */ id) => (id === "thread" ? thread : null), querySelectorAll: () => [] };
/** @type {Record<string, any>} */
const tasks = {};
const UIStore = { getTask: (/** @type {string} */ id) => tasks[id] || null };
const sandbox = { document, UIStore, window: { addEventListener() {} }, setTimeout, clearTimeout, requestAnimationFrame: () => 0 };
vm.createContext(sandbox);
vm.runInContext(`${src}; this.NovaSay = NovaSay;`, sandbox);
const state = () => sandbox.NovaSay.threadState();

// The thread as the chat draws it: an answer in, a turn at work (its steps
// and the slot its words come into), a turn waiting, a turn that failed.
const answer = () => el("entry", { "data-kind": "answer" });
const step = (/** @type {string} */ s) => el("", { "data-step-state": s });
const turn = (/** @type {any[]} */ steps, words = "") => el("entry", { "data-kind": "turn" }, [el("msg", {}, [el("step-list", { "data-steps-live": "t1" }, steps), el("pre", { "data-live": "t1" }, [], words)])]);
const waiting = () => el("entry", { "data-kind": "turn" }, [el("msg", {}, [el("small faint")])]);
const failed = () => el("entry", { "data-kind": "turn" }, [el("msg", {}, [el("small bad")])]);

// A running task elsewhere makes the app "working"; this conversation, its
// answer in, stays at rest.
root.dataset.novaAvatarState = "working";
thread = node([answer()]);
assert.equal(state(), "ready", "work elsewhere says this answered conversation is working");
// Its own answer at work, its own task card running, its own ask waiting.
thread = node([turn([])]);
assert.equal(state(), "thinking", "an answer with nothing done yet is thinking");
thread = node([turn([step("done"), step("running")])]);
assert.equal(state(), "working");
thread = node([turn([step("done")])]);
assert.equal(state(), "working", "between steps it is still working");
thread = node([turn([step("done")], "The flights are")]);
assert.equal(state(), "thinking", "writing the answer is thinking");
tasks.t1 = { plan: { units: [{ goal: "Find flights", status: "pending" }, { goal: "Old idea", status: "dropped" }] } };
thread = node([turn([])]);
assert.equal(state(), "planning", "a plan laid out with nothing started is planning");
delete tasks.t1;
thread = node([answer(), el("tcard", { "data-status": "running" })]);
assert.equal(state(), "working", "this conversation's running task is not said");
thread = node([el("st need")]);
assert.equal(state(), "waiting");
thread = node([waiting()]);
assert.equal(state(), "waiting", "a turn waiting on the person");
thread = node([failed(), answer()]);
assert.equal(state(), "ready", "a turn that failed is not at work");
// The person's own states hold wherever they are.
root.dataset.novaAvatarState = "control";
thread = node([]);
assert.equal(state(), "control");
root.dataset.novaAvatarState = "listening";
assert.equal(state(), "listening");
// The words for work say no more than is known.
assert.doesNotMatch(src, /Working across your apps/, "the line claims work across apps it does not know of");
// Its look follows its own state, not the app's.
const css = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../ui/nova-widgets.css"), "utf8") + readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../ui/nova.css"), "utf8");
assert.doesNotMatch(css, /data-nova-(avatar-)?state[^{]*\.nova-say-state/, "the line's look follows the app's state");
console.log("composer-line-check: ok");
