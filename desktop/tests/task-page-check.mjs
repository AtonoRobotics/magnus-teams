// A task with no conversation has a page of its own to steer it from
// (decisions/2026-11-30-a-task-page-to-steer-from.md):
// - #/task/{id} draws the page for a task with no conversation, and opening
//   such a task from anywhere (Tasks, a box) goes there, not beside another
//   conversation;
// - it says where the task stands, with Pause, Resume, Stop or Delete;
// - its plan is edited in place: change a step, add, move or remove one, and
//   Save sends the plan with the version it was made from;
// - its box steers it; a paused one continues with the instruction; once it
//   has ended the box starts a new task from the request as changed;
// - the panel's Steer box beside a conversation sends too.
import assert from "node:assert/strict";
import { readAppBundle } from "./app-bundle.mjs";
import { loadServer } from "./server-harness.mjs";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const read = (/** @type {string} */ f) => readFileSync(join(here, "../ui", f), "utf8");
const page = read("task-page.js"), app = readAppBundle(), index = read("index.html");
const assets = readFileSync(join(here, "../../crates/magnus/src/ui/assets.rs"), "utf8");

// The client asks the server as the endpoints are.
const { Server, calls } = loadServer({ "POST /v1/tasks": { task_id: "t2" } });
await Server.tasks.plan("t1", { version: 1, units: [{ id: "u1", goal: "x" }] });
await Server.tasks.start("Do it again", "p1");
assert.deepEqual(calls.map(c => [c[0], c[1]]), [["POST", "/v1/tasks/t1/plan"], ["POST", "/v1/tasks"]]);
assert.deepEqual(JSON.parse(JSON.stringify(calls[1][2])), { text: "Do it again", project: "p1" });

/** A part of the fake page: what was drawn in it, and where it sits. */
class El {
  /** @param {string} key */
  constructor(key) { this.key = key; this._html = null; this.hidden = false; this.value = ""; this.dataset = {}; this.attrs = new Set(); }
  toggleAttribute(/** @type {string} */ a, /** @type {boolean} */ on) { if (on) this.attrs.add(a); else this.attrs.delete(a); }
  focus() {}
}
/** The page's main, with its parts found by the selectors task-page.js asks for. */
function fakeMain() {
  const parts = /** @type {Record<string, El>} */ ({});
  /** @type {Record<string, Function[]>} */
  const on = {};
  const main = {
    _html: null, parts, on,
    addEventListener(/** @type {string} */ type, /** @type {Function} */ fn) { (on[type] ||= []).push(fn); },
    querySelector(/** @type {string} */ sel) {
      const m = sel.match(/^\[data-tp="(\w+)"\]$/);
      if (m) return parts[m[1]] || null;
      if (sel === "[data-tp-composer]") return parts.composer;
      if (sel === ".task-page") return parts.page;
      if (sel === "#tp-text") return parts.text;
      if (sel === "[data-tp-composer] button[type=submit]") return parts.submit;
      if (sel === "[data-tp-result]") return null;
      if (sel === "[data-unit=goal]") return null;
      return null;
    },
  };
  for (const k of ["head", "waiting", "plan", "result", "steps", "request", "composer", "page", "text", "submit"]) parts[k] = new El(k);
  return main;
}

/** An element a click or an input lands on. @param {Record<string, string>} data @param {string} [row] */
function target(data, row) {
  const rowEl = row === undefined ? null : { dataset: { i: row } };
  const self = {
    dataset: data, value: data.value ?? "",
    closest(/** @type {string} */ sel) {
      const want = sel.match(/^\[data-([\w-]+)\]$/)?.[1].replace(/-(\w)/g, (_, c) => c.toUpperCase());
      if (sel === "[data-i]") return rowEl;
      if (want && want in data) return self;
      return null;
    },
    matches(/** @type {string} */ sel) { return sel === "[data-tp-composer]" && data.composer === "1"; },
  };
  return self;
}

/** Load task-page.js with the task the server holds. @param {any} task */
function load(task) {
  const sent = /** @type {any[]} */ ([]);
  const toasts = /** @type {string[]} */ ([]);
  const ctx = {
    console, JSON, String, Number, Object, Array, Set, Promise, Error,
    App: { seq: 1, inbox: [], projects: [], redraw: null },
    location: { hash: "#/task/t1" },
    document: { querySelector: () => null },
    ENDED: ["completed", "failed", "cancelled"],
    WAITING: { paused_by_user: "Paused by you" },
    Magnus: { live: () => () => {} },
    Server: { tasks: {
      get: async () => structuredClone(task),
      timeline: async () => ({ steps: [], notices: [] }),
      pause: async (/** @type {string} */ id) => { sent.push(["pause", id]); },
      resume: async (/** @type {string} */ id) => { sent.push(["resume", id]); },
      cancel: async (/** @type {string} */ id) => { sent.push(["cancel", id]); },
      steer: async (/** @type {string} */ id, /** @type {string} */ text) => { sent.push(["steer", id, text]); },
      plan: async (/** @type {string} */ id, /** @type {any} */ body) => { sent.push(["plan", id, body]); },
      start: async (/** @type {string} */ text, /** @type {string} */ project) => { sent.push(["start", text, project]); return { task_id: "t9" }; },
    } },
    paint: (/** @type {any} */ el, /** @type {string} */ html) => { if (!el || el._html === html) return false; el._html = html; return true; },
    esc: (/** @type {any} */ s) => String(s ?? "").replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;"),
    enc: encodeURIComponent,
    standing: (/** @type {any} */ t) => ["", t.status === "completed" ? "" : `<span class="chip">${t.status}</span>`],
    chip: (/** @type {string} */ s) => `<span class="chip">${s}</span>`,
    statusLineSlot: () => "", trashButton: (/** @type {string} */ id, /** @type {string} */ l, /** @type {string} */ then) => `<button data-trash="${id}" data-then="${then}">${l}</button>`,
    moveControl: () => "", card: () => "", plan: (/** @type {any} */ t) => `<table>${(t.plan?.units || []).map((/** @type {any} */ u) => `<tr><td>${u.goal}</td></tr>`).join("")}</table>`,
    deliverable: () => [], latestOutputs: () => [], fileRow: () => "", evidenceSection: () => "", verdictBar: () => "<div data-verdict-for></div>",
    trace: () => "<div class='step'></div>", fileChip: () => "", fill: () => {},
    toast: (/** @type {string} */ m) => toasts.push(m), ask: async () => true, onLeave: () => {},
  };
  vm.createContext(ctx);
  vm.runInContext(`${page}\nthis.TaskPage = TaskPage;`, ctx);
  return { ctx: /** @type {any} */ (ctx), sent, toasts };
}
const settle = () => new Promise(r => setTimeout(r, 0));
/** @param {any} main @param {string} type @param {any} t */
async function fire(main, type, t) { for (const fn of main.on[type] || []) await fn({ target: t, preventDefault() {} }); await settle(); }

const running = { task_id: "t1", status: "running", title: "Follow up with Edward", text: "Follow up with Edward about the case.", project: null, plan_version: 1, plan: { units: [{ id: "u1", goal: "Read the Nov 23 thread", status: "active" }, { id: "u2", goal: "Draft the follow-up" }] } };

// Where it stands, and the box to steer it.
{
  const { ctx, sent } = load(running);
  const main = fakeMain();
  await ctx.TaskPage.show(main, "t1");
  const head = main.parts.head._html;
  assert.ok(head.includes('data-tp-act="pause"') && head.includes('data-tp-act="stop"') && !head.includes('data-tp-act="resume"'), "a running task cannot be paused and stopped");
  assert.ok(head.includes('href="#/tasks"'), "the page does not lead back to Tasks");
  assert.match(main.parts.composer._html, />Steer<\/button>/, "a running task has no Steer box");
  assert.match(main.parts.plan._html, /data-tp-act="edit-plan">Edit plan</, "the plan cannot be edited");

  // The plan, edited in place: a step changed, one added, one moved, one removed.
  await fire(main, "click", target({ tpAct: "edit-plan" }));
  assert.equal((main.parts.plan._html.match(/<li class="tp-unit"/g) || []).length, 2, "the plan's steps are not each a form");
  await fire(main, "input", target({ unit: "goal", value: "Read the Nov 23 thread again" }, "0"));
  await fire(main, "click", target({ tpUnit: "add" }));
  await fire(main, "input", target({ unit: "goal", value: "Copy Jazlyn" }, "2"));
  await fire(main, "input", target({ unit: "done_when", value: "Jazlyn is on the draft" }, "2"));
  await fire(main, "click", target({ tpUnit: "up" }, "2"));
  await fire(main, "click", target({ tpUnit: "remove" }, "2"));
  await fire(main, "input", target({ unit: "status", value: "done" }, "0"));
  await fire(main, "click", target({ tpAct: "save-plan" }));
  const plan = sent.find(s => s[0] === "plan");
  assert.ok(plan, "Save did not send the plan");
  assert.deepEqual(JSON.parse(JSON.stringify(plan[2])), { version: 1, units: [
    { id: "u1", goal: "Read the Nov 23 thread again", done_when: "", status: "done" },
    { id: "u3", goal: "Copy Jazlyn", status: "pending", done_when: "Jazlyn is on the draft" },
  ] }, "the plan sent is not the plan as edited");

  // Steered.
  main.parts.text.value = "Keep it short.";
  await fire(main, "submit", target({ composer: "1" }));
  assert.deepEqual(JSON.parse(JSON.stringify(sent.filter(s => s[0] === "steer" || s[0] === "resume"))), [["steer", "t1", "Keep it short."]], "a running task was not steered, or was resumed");
}

// A paused one continues with the instruction.
{
  const { ctx, sent } = load({ ...running, status: "suspended", waiting_on: "paused_by_user" });
  const main = fakeMain();
  await ctx.TaskPage.show(main, "t1");
  assert.match(main.parts.head._html, /data-tp-act="resume"/, "a paused task cannot be resumed");
  assert.match(main.parts.composer._html, />Steer and continue<\/button>/);
  main.parts.text.value = "Mention Dec 5.";
  await fire(main, "submit", target({ composer: "1" }));
  assert.deepEqual(JSON.parse(JSON.stringify(sent)), [["steer", "t1", "Mention Dec 5."], ["resume", "t1"]], "a paused task was not steered and continued");
}

// Waiting on the person's answer: steered, never resumed past the question.
{
  const { ctx, sent } = load({ ...running, status: "suspended", waiting_on: "question", waiting_item: "i1" });
  const main = fakeMain();
  await ctx.TaskPage.show(main, "t1");
  assert.ok(!main.parts.head._html.includes('data-tp-act="resume"'), "a task waiting on an answer can be resumed past it");
  main.parts.text.value = "Use the second option.";
  await fire(main, "submit", target({ composer: "1" }));
  assert.deepEqual(JSON.parse(JSON.stringify(sent)), [["steer", "t1", "Use the second option."]]);
}

// Once it has ended: its status says so, the plan is read only, and the box starts it again as changed.
{
  const { ctx, sent } = load({ ...running, status: "completed", project: "p1" });
  const main = fakeMain();
  await ctx.TaskPage.show(main, "t1");
  assert.match(main.parts.head._html, /<span class="chip">completed<\/span>/, "a finished task does not say it finished");
  assert.match(main.parts.head._html, /data-trash="t1" data-then="#\/tasks"/, "a finished task cannot be deleted");
  assert.ok(!main.parts.plan._html.includes("edit-plan"), "a finished task's plan can be edited");
  assert.ok(main.parts.page.attrs.has("data-ended"), "a finished task's result does not lead");
  assert.match(main.parts.composer._html, /<textarea id="tp-text"[^>]*>Follow up with Edward about the case\.<\/textarea>/, "the request is not there to change");
  main.parts.text.value = "Follow up with Edward and Jazlyn.";
  await fire(main, "submit", target({ composer: "1" }));
  assert.deepEqual(JSON.parse(JSON.stringify(sent)), [["start", "Follow up with Edward and Jazlyn.", "p1"]]);
  assert.equal(ctx.location.hash, "#/task/t9", "the new task is not opened");
}

// Wired into the app.
assert.match(app, /if \(!t\.thread\) \{\s*App\.workspace = false; App\.thread = null; closePanel\(\); sidebar\(\);\s*return TaskPage\.show\(main, id\);/, "#/task does not draw the page for a task with no conversation");
assert.match(app, /if \(tk && !options\.auto && \(App\.tasks \|\| \[\]\)\.some\(t => t\.task_id === tk\[1\] && !t\.thread\)\) \{ location\.hash = `#\/task\/\$\{enc\(tk\[1\]\)\}`; return; \}/, "a task with no conversation still opens beside another one");
assert.match(app, /el\.addEventListener\("submit", async e => \{\s*const form = e\.target\.closest\?\.\("\[data-task-steer\]"\);[\s\S]{0,200}await TaskPage\.steer\(form\.dataset\.taskSteer, text\)/, "the panel's Steer box sends nothing");
assert.ok(index.indexOf('<script src="task-page.js"></script>') > index.indexOf('<script src="tasks-schedules.js"></script>'), "index.html does not load task-page.js");
assert.match(assets, /\("task-page\.js", "text\/javascript; charset=utf-8", include_bytes!\("\.\.\/\.\.\/\.\.\/\.\.\/desktop\/ui\/task-page\.js"\)\)/, "the server does not serve task-page.js");
console.log("task page check passed");
