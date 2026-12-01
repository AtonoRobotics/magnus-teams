// Every task has a page of its own, with everything shown in plain words
// (decisions/2026-11-30-a-task-page-to-steer-from.md,
// decisions/2026-12-01-tasks-are-a-page-with-their-steps-shown.md):
// - #/task/{id} draws the page for every task, and opening a task from
//   anywhere (Tasks, a conversation's card, a box) goes there, never beside
//   a conversation; one with a conversation links back to it;
// - it says where the task stands, with Pause, Resume, Stop or Delete;
// - every step shows at once, in plain words, with how it went, why a failed
//   one did not work, and its technical input and result under Details;
// - its plan is a numbered checklist in plain words, edited in place: change
//   a step, add, move or remove one, and Save sends the plan with the version
//   it was made from;
// - its box steers it; a paused one continues with the instruction; once it
//   has ended the box starts a new task from the request as changed;
// - Tasks is a page in the navigation, not a tab beside a conversation.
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
      timeline: async () => structuredClone(timeline),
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
    moveControl: () => "", card: () => "", appOfferCard: () => "", subAgentsCard: () => "",
    deliverable: () => [], latestOutputs: () => [], fileRow: () => "", evidenceSection: () => "", verdictBar: () => "<div data-verdict-for></div>",
    fieldValue: (/** @type {any} */ v) => `<pre>${JSON.stringify(v)}</pre>`, fileChip: () => "", fill: () => {},
    toast: (/** @type {string} */ m) => toasts.push(m), ask: async () => true, onLeave: () => {},
  };
  vm.createContext(ctx);
  vm.runInContext(`${page}\nthis.TaskPage = TaskPage;`, ctx);
  return { ctx: /** @type {any} */ (ctx), sent, toasts };
}
const settle = () => new Promise(r => setTimeout(r, 0));
/** @param {any} main @param {string} type @param {any} t */
async function fire(main, type, t) { for (const fn of main.on[type] || []) await fn({ target: t, preventDefault() {} }); await settle(); }

/** Its steps as the server gives them: each call with what it did in plain words. */
const timeline = { steps: [
  { step: 1, text: "First I read the thread.", calls: [
    { call_id: "c1", tool: "mail__read", doing: "Reading your email", issuer: "model", input: { q: "Edward" }, decisions: [{ stage: "policy", outcome: "allow" }], result: "3 messages", is_error: false },
    { call_id: "c2", tool: "mail__send", doing: "Sending an email", issuer: "model", input: { to: "e@x.example" }, decisions: [{ stage: "approval", outcome: "ask" }], result: "Mailbox is full\nretry later", is_error: true },
  ] },
  { step: 2, text: "", calls: [
    { call_id: "c3", tool: "slack__post", doing: "Posting in Slack", issuer: "model", input: {}, decisions: [{ stage: "policy", outcome: "deny" }], result: null, is_error: null },
  ] },
], notices: [{ step: 2, seq: 1, text: "The budget is half spent." }] };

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
  assert.ok(!head.includes("Open conversation"), "a task with no conversation links to one");

  // Every step, shown at once in plain words.
  const steps = main.parts.steps._html;
  assert.ok(!/data-tp-act="steps"|issued by|Kernel/.test(steps), "the steps are hidden or say it in technical words");
  assert.match(steps, /data-step-state="done"><span class="tp-mark" title="Done">✓<\/span><div class="tp-did-body"><span>Reading your email<\/span>/, "a done step is not its plain words with a tick");
  assert.match(steps, /data-step-state="failed">[\s\S]*?Sending an email<\/span> <span class="chip warn">Needed your approval<\/span><p class="small tp-why">Mailbox is full<\/p>/, "a failed step does not say why, or that it needed approval");
  assert.match(steps, /data-step-state="running">[\s\S]*?Posting in Slack<\/span> <span class="chip bad">Refused<\/span>/, "a refused step does not say so");
  assert.match(steps, /<summary class="small">Details<\/summary>[\s\S]*?<span class="mono">mail__read<\/span>/, "the technical input and result are not under Details");
  assert.match(steps, /<h3>Notes Magnus was given<\/h3>[\s\S]*The budget is half spent\./, "the notes Magnus was given are not shown");
  assert.match(steps, /First I read the thread\./, "what Magnus said at a step is not shown");

  // The plan, in plain words: numbered, with no ids or versions.
  const planRead = main.parts.plan._html;
  assert.match(planRead, /<ol class="tp-plan"><li data-unit-status="active">[\s\S]*Working on it[\s\S]*Not started/, "the plan's statuses are not plain words");
  assert.ok(!/u1|u2|Version|agent's own account/.test(planRead), "the plan shows its ids or version");

  // The plan, edited in place: a step changed, one added, one moved, one removed.
  await fire(main, "click", target({ tpAct: "edit-plan" }));
  assert.equal((main.parts.plan._html.match(/<li class="tp-unit"/g) || []).length, 2, "the plan's steps are not each a form");
  assert.match(main.parts.plan._html, /<option value="active" selected>Working on it<\/option>/, "a step's status is not picked in plain words");
  assert.ok(!/editing version|>u1</.test(main.parts.plan._html), "the plan being edited shows its ids or version");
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
  assert.match(main.parts.plan._html, /<li data-unit-status="not-done">[\s\S]*?Not done<\/span><\/li><li data-unit-status="not-done">/, "a finished task's plan says a step is still being worked on or to come");
  assert.match(main.parts.steps._html, /data-step-state="stopped">[\s\S]*?Posting in Slack/, "a finished task's step with no result is not marked stopped");
  assert.match(main.parts.composer._html, /<textarea id="tp-text"[^>]*>Follow up with Edward about the case\.<\/textarea>/, "the request is not there to change");
  main.parts.text.value = "Follow up with Edward and Jazlyn.";
  await fire(main, "submit", target({ composer: "1" }));
  assert.deepEqual(JSON.parse(JSON.stringify(sent)), [["start", "Follow up with Edward and Jazlyn.", "p1"]]);
  assert.equal(ctx.location.hash, "#/task/t9", "the new task is not opened");
}

// A task with a conversation links back to it.
{
  const { ctx } = load({ ...running, thread: "th1" });
  const main = fakeMain();
  await ctx.TaskPage.show(main, "t1");
  assert.match(main.parts.head._html, /<a class="button" href="#\/chat\/th1" data-tp-conversation>Open conversation<\/a>/, "a task with a conversation does not link back to it");
}

// A row on the Tasks page: where the task stands and its step, in plain words, opening its page.
{
  const ctx = /** @type {any} */ ({ String, Object, Map, Set, App: { tasks: [], schedules: [] }, ENDED: ["completed", "failed", "cancelled"], WAITING: { question: "waiting for your answer" },
    esc: (/** @type {any} */ s) => String(s ?? ""), enc: encodeURIComponent, when: () => "now", chip: (/** @type {string} */ st) => `<span class="chip">${st}</span>`, icon: () => "" });
  vm.createContext(ctx);
  vm.runInContext(`${read("tasks-schedules.js")}\nthis.taskRow = taskRow;`, ctx);
  const row = ctx.taskRow({ task_id: "t1", title: "Follow up", text: "x", status: "running", recent_steps: [{ doing: "Reading your email", state: "done" }, { doing: "Sending an email", state: "running" }] });
  assert.match(row, /<a href="#\/task\/t1"><span class="ttl"[^>]*>Follow up<\/span><span class="chip">running<\/span><span class="small muted why">Now: Sending an email<\/span>/, "a running task's row does not say what it is doing");
  assert.ok(!row.includes("data-open"), "a task's row opens beside a conversation");
  assert.match(ctx.taskRow({ task_id: "t2", title: "Done one", text: "x", status: "completed", recent_steps: [{ doing: "Sending an email", state: "done" }] }), /Last step: Sending an email/, "a finished task's row does not say its last step");
  assert.match(ctx.taskRow({ task_id: "t3", title: "Asks", text: "x", status: "suspended", waiting_on: "question", needs_you: true }), /<span class="chip warn">Needs you<\/span><span class="small muted why">waiting for your answer</, "a task that needs the person does not say so");
}

// Wired into the app: every task opens its page, Tasks is a page in the navigation.
assert.match(app, /route\(\/\^#\\\/task\\\/\(\[\^\/\]\+\)\$\/, \(main, id\) => TaskPage\.show\(main, id\)\);/, "#/task does not draw the task's page");
assert.match(app, /route\(\/\^#\\\/tasks\$\/, main => showTasks\(main\)\);/, "#/tasks is not a page");
assert.match(app, /if \(tk\) \{ location\.hash = `#\/task\/\$\{enc\(tk\[1\]\)\}`; return; \}/, "a task still opens beside a conversation");
assert.match(app, /if \(task\) \{ location\.hash=`#\/task\/\$\{enc\(task\[1\]\)\}`; return; \}/, "a task's row in a conversation does not open its page");
assert.match(app, /more\("#\/tasks","nav-tasks",/, "Tasks is not in the navigation");
assert.ok(!/\["tasks", "Tasks"|tasks: \(\) => plain/.test(app), "the panel still has a Tasks tab or a task view");
assert.ok(index.indexOf('<script src="task-page.js"></script>') > index.indexOf('<script src="tasks-schedules.js"></script>'), "index.html does not load task-page.js");
assert.match(assets, /\("task-page\.js", "text\/javascript; charset=utf-8", include_bytes!\("\.\.\/\.\.\/\.\.\/\.\.\/desktop\/ui\/task-page\.js"\)\)/, "the server does not serve task-page.js");
console.log("task page check passed");
