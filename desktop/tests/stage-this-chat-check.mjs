// In a conversation, the stage under it shows that conversation's own work
// and decisions. Another chat's task (running, just finished, or waiting on
// a decision) stayed pinned to every chat; it is on Home, in Tasks and in
// Approvals instead.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const noop = () => {};
const el = () => ({ dataset: {}, style: {}, classList: { add: noop, remove: noop, toggle: noop, contains: () => false }, addEventListener: noop, querySelector: () => null, querySelectorAll: () => [], getAttribute: () => null });
const now = new Date().toISOString();
const ctx = vm.createContext({
  console, Date, Map, Set, Promise, JSON, Math, Number, String, Array, Object, RegExp, Error,
  setTimeout: () => 1, clearTimeout: noop, requestAnimationFrame: () => 1,
  ResizeObserver: class { observe() {} disconnect() {} }, MutationObserver: class { observe() {} disconnect() {} },
  window: { addEventListener: noop }, addEventListener: noop,
  document: { ...el(), documentElement: el(), body: el(), addEventListener: noop },
  ENDED: ["completed", "failed", "cancelled"],
  needsYou: t => t.status === "suspended",
  firstLine: s => String(s || "").split("\n")[0],
  when: () => "now", enc: encodeURIComponent,
  Panel: { what: null },
  NovaBoxes: { isClosed: () => false },
  Server: {},
  App: {
    thread: "th_here", feed: { ended: [{ task_id: "t_done_there", title: "Shortlist investors", status: "completed" }] },
    tasks: [
      { task_id: "t_here", thread: "th_here", status: "running", title: "Here", created_at: now },
      { task_id: "t_run_there", thread: "th_there", status: "running", title: "Running there", created_at: now },
      { task_id: "t_done_there", thread: "th_there", status: "completed", title: "Shortlist investors", created_at: now, ended_at: now },
      { task_id: "t_wait_there", thread: "th_there", status: "suspended", title: "Waiting there", created_at: now },
    ],
    inbox: [{ id: "i_there", task_id: "t_wait_there" }, { id: "i_app" }],
  },
});
ctx.needsMe = () => ctx.App.inbox;
vm.runInContext(`${fs.readFileSync(path.join(ROOT, "desktop/ui/nova-stage.js"), "utf8")}\nthis.NovaStage = NovaStage;`, ctx);

const shown = await ctx.NovaStage.boxes();
const tasks = shown.map(b => b.taskId || (b.open || "").replace(/^task:/, "")).filter(Boolean);
assert.ok(tasks.includes("t_here"), "this conversation's own task is not shown");
for (const other of ["t_run_there", "t_done_there", "t_wait_there"]) assert.ok(!tasks.includes(other), `another chat's task ${other} is shown in this one`);
const items = shown.map(b => b.item).filter(Boolean);
assert.ok(!items.includes("i_there"), "another chat's decision is shown in this one");
assert.ok(items.includes("i_app"), "a decision of no task is not shown");
assert.ok(!shown.some(b => b.key === "away"), "Since you were away is shown in a conversation");

// On Home, everything is.
ctx.App.thread = null;
const home = (await ctx.NovaStage.boxes()).map(b => b.key);
assert.ok(home.includes("recent") || home.includes("away"), "Home lost the work done elsewhere");
console.log("stage-this-chat-check: ok");
