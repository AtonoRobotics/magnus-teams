// Fast-tier unit checks for consolidated UX Next modules:
// ComposerCommands (/ and @ with real fileId attachment), UndoToast, DocEditor,
// WorkQueue, and CommandBar (Shortcuts modal wiring, You page, and file targets).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const read = f => readFileSync(join(here, "../ui", f), "utf8");

function loadModule(file, exportName, extra = {}) {
  const ctx = {
    console, setTimeout, clearTimeout,
    App: {
      projects: [{ id: "p1", name: "Q4 Launch" }],
      files: [{ id: "f1", name: "pricing-memo.md" }],
      connectors: [{ name: "gmail", title: "Gmail", state: "connected" }],
      threads: [{ thread: "t1", title: "Vendor Audit" }],
      tasks: [{ task_id: "k1", title: "Renewals", status: "running" }],
      schedules: [{ id: "s1", title: "Weekly Digest", paused: false }],
      workspaces: [],
    },
    displayTitle: s => s,
    enc: encodeURIComponent,
    esc: s => String(s ?? ""),
    ...extra,
  };
  ctx.globalThis = ctx;
  vm.createContext(ctx);
  vm.runInContext(`${read(file)}\nglobalThis.${exportName} = ${exportName};`, ctx);
  return ctx[exportName];
}

// 1. ComposerCommands: / workflows and @ typed context mentions (with real fileId).
const ComposerCommands = loadModule("composer-commands.js", "ComposerCommands");
const slashTrig = ComposerCommands.triggerAt("hello /pl", 9);
assert.deepEqual({ ...slashTrig }, { kind: "/", query: "pl", start: 6, end: 9 });
const slashChoices = ComposerCommands.items(slashTrig);
assert.equal(slashChoices[0].token, "/plan");
const applied = ComposerCommands.apply("hello /pl", slashTrig, slashChoices[0]);
assert.equal(applied.text, "hello ");
assert.equal(applied.chip.token, "/plan");

const atTrig = ComposerCommands.triggerAt("check @pric", 11);
assert.equal(atTrig.kind, "@");
const atChoices = ComposerCommands.items(atTrig, { mentions: () => [{ name: "alice", agent: false }] });
const fileChoice = atChoices.find(c => c.token === "@file:pricing-memo.md");
assert.ok(fileChoice && fileChoice.fileId === "f1", "@ context resolves files with their real fileId");
assert.ok(atChoices.some(c => c.token === "@alice" && c.inline === true), "@ context preserves inline people");
const payload = ComposerCommands.composePayload("Ship memo", [slashChoices[0], fileChoice]);
assert.match(payload, /\[\/plan\]/);
assert.match(payload, /Context: @file:pricing-memo\.md/);
assert.match(payload, /Ship memo/);

// 2. UndoToast: 5s window, cancel restores without committing, flush commits immediately.
const UndoToast = loadModule("undo-toast.js", "UndoToast");
assert.equal(UndoToast.UNDO_WINDOW_MS, 5000);
let committed = 0, undone = 0;
UndoToast.schedule({ label: "Dismissed", delayMs: 5000, commit: () => { committed++; }, undo: () => { undone++; } });
assert.equal(UndoToast.isPending(), true);
assert.equal(UndoToast.cancel(), true);
assert.equal(committed, 0);
assert.equal(undone, 1);
UndoToast.schedule({ label: "Dismissed 2", delayMs: 5000, commit: () => { committed++; }, undo: () => { undone++; } });
UndoToast.flush();
assert.equal(committed, 1);
assert.equal(UndoToast.isPending(), false);

// 3. DocEditor: clean modal with real onSave and optional onAsk in chat.
let savedBody = null, askedChat = null;
const listeners = {};
const editorEl = { value: "Initial body", focus() {} };
const promptEl = { value: "Tighten opening" };
const statusEl = { textContent: "" };
const saveBtn = { disabled: false };
const dialogEl = {
  innerHTML: "", className: "", open: false,
  setAttribute() {},
  addEventListener: (k, fn) => { listeners[k] = fn; },
  querySelector: sel => sel === "[data-doc-editor]" ? editorEl : sel === "[data-doc-prompt]" ? promptEl : sel === "[data-doc-status]" ? statusEl : sel === "[data-doc-save]" ? saveBtn : null,
  showModal() { this.open = true; },
  close() { this.open = false; listeners.close?.(); },
  remove() {},
};
const DocEditor = loadModule("doc-editor.js", "DocEditor", {
  document: { querySelector: () => null, createElement: () => dialogEl, body: { append() {} } },
  toast: () => {},
});
DocEditor.open({
  title: "pricing-memo.md",
  content: "Initial body",
  onSave: async text => { savedBody = text; },
  onAsk: (req, text) => { askedChat = [req, text]; },
});
assert.match(dialogEl.innerHTML, /data-doc-save/);
assert.match(dialogEl.innerHTML, /data-doc-ask/);
editorEl.value = "Updated body";
listeners.input({ target: editorEl });
assert.equal(statusEl.textContent, "Unsaved changes");
await listeners.click({ target: { closest: s => s === "[data-doc-save]" ? saveBtn : null } });
assert.equal(savedBody, "Updated body");
assert.equal(statusEl.textContent, "Saved");
listeners.submit({ target: { closest: s => s === "[data-doc-ask]" ? {} : null }, preventDefault() {} });
assert.deepEqual(JSON.parse(JSON.stringify(askedChat)), ["Tighten opening", "Updated body"]);

// 4. WorkQueue: compact ambient pill strip.
const WorkQueue = loadModule("work-queue.js", "WorkQueue");
assert.equal(WorkQueue.html({ running: 0, waiting: 0, sessionUpdates: false }), "");
const wq = WorkQueue.html({ running: 2, waiting: 1, sessionUpdates: true });
assert.match(wq, /2 running/);
assert.match(wq, /1 needs you/);
assert.match(wq, /data-act="dismiss-updates"/);

// 5. CommandBar: unified personal + You + Shortcuts modal + file jump actions.
let shortcutsOpened = 0, openedPanel = null;
const CommandBar = loadModule("command-bar.js", "CommandBar", {
  needsMe: () => [{ id: "a1", summary: "Approve email" }],
  batchableApprovals: () => [],
  Workspace: { openShortcutsModal: () => { shortcutsOpened++; } },
  openPanel: id => { openedPanel = id; },
  location: { hash: "#/home" },
});
const allCmds = CommandBar.items("");
assert.ok(allCmds.some(c => c.label.includes("Approve next ask")), "CommandBar includes Approve next ask");
assert.ok(!allCmds.some(c => c.label.includes("Split Co-Edit")), "CommandBar drops fake Scratchpad");
const youCmd = CommandBar.items("what magnus knows")[0];
assert.ok(youCmd, "CommandBar surfaces #/you page");
const scCmd = CommandBar.items("keyboard shortcuts")[0];
scCmd.run();
assert.equal(shortcutsOpened, 1, "Keyboard shortcuts command calls Workspace.openShortcutsModal()");
const fileCmd = CommandBar.items("pricing-memo").find(c => c.kind === "File");
assert.ok(fileCmd && fileCmd.label === "pricing-memo.md", "CommandBar fuzzy-searches files");
fileCmd.run();
assert.equal(openedPanel, "file:f1", "CommandBar opens the specific file panel");
const schedCmds = CommandBar.items("weekly digest");
assert.ok(schedCmds.some(c => c.kind === "Schedule"), "CommandBar fuzzy-searches schedules");

console.log("ux-next-check: ok");
