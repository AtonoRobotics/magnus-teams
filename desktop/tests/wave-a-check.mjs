// Wave A regression checks: schedule Run now / Edit, task Pause (on its page), deck & table exports,
// deliverable bar, personal spend meter, Memory & Promises settings tab and approval
// card fixes.
import assert from "node:assert/strict";
import { readAppBundle } from "./app-bundle.mjs";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const read = f => readFileSync(join(root, f), "utf8");

const app = readAppBundle();
const ts = read("desktop/ui/tasks-schedules.js");
const taskPage = read("desktop/ui/task-page.js");
const compose = read("desktop/ui/compose.js");
const frames = read("desktop/ui/composed-frames.js");
const chatView = read("desktop/ui/chat-view.js");
const settings = read("desktop/ui/settings-sections.js");

// 1. Schedule controls: Run now + Edit form; a live schedule has Stop (ends it, keeps it) and
// Delete (removes it), which do different things (owner, 2026-11-23).
assert.ok(ts.includes('data-act="run-schedule"'), "scheduleButtons offers Run now");
assert.ok(ts.includes('data-act="stop-schedule"') && app.includes('case "stop-schedule":') && app.includes("Server.schedules.stop("), "a live schedule offers Stop schedule, which keeps it");
assert.ok(ts.includes('data-edit-schedule='), "scheduleView offers inline schedule edit form");
assert.ok(app.includes('case "run-schedule":') && app.includes("Server.schedules.run("), "wirePanel handles run-schedule");
assert.ok(app.includes("form[data-edit-schedule]") && app.includes("Server.schedules.edit("), "wirePanel handles schedule editing");

// 2. Task Pause & paused_by_user waiting text.
assert.ok(app.includes('paused_by_user: "paused by you"'), "WAITING includes paused_by_user");
assert.ok(taskPage.includes('data-tp-act="pause"') && taskPage.includes("Server.tasks.pause("), "a task's page offers Pause");

// 3. Deck PPTX/PDF export, Table Copy/CSV, HTML Fullscreen, Deliverable toolbar, data-ui-id.
assert.ok(compose.includes('class="deck-export" data-format="pptx"') && compose.includes('data-format="pdf"'), "compose.js renders deck PPTX and PDF export buttons");
assert.ok(compose.includes('class="table-btn table-copy"') && compose.includes('table-btn table-csv'), "compose.js renders table Copy and CSV buttons");
assert.ok(chatView.includes('data-ui-id="${esc(p.id || "")}"'), "chat-view.js emits data-ui-id on .ui-block");
assert.ok(frames.includes("wireFrameExports") && frames.includes("/v1/ui/docs/") && frames.includes("data-html-fullscreen"), "composed-frames.js wires deck/table exports and HTML fullscreen");
assert.ok(taskPage.includes("tp-result-acts") && taskPage.includes('data-tp-act="copy"') && taskPage.includes('data-tp-act="download"'), "a task's page offers Copy and Download for its result");

// 4. Personal Spend Meter and Memory & Promises tab.
assert.ok(settings.includes("function personalSpendCard(") && settings.includes("Server.spend.get()"), "settings-sections.js renders personal spend meter");
assert.ok(settings.includes("async function memorySection(") && settings.includes("Server.memory.list()") && settings.includes("Server.memory.playbook()"), "settings-sections.js provides personal Memory & Playbook section");
assert.ok(app.includes('["memory", "Memory & Promises", memorySection'), "Settings modal includes Memory & Promises tab");

// 5. Approval card fixes.
assert.ok(!app.includes("Settings → Rules"), "Allow always toast does not reference nonexistent Settings -> Rules tab");
assert.ok(app.includes('approval: ["approve", "reject"') && app.includes('Open →</a>'), "needsInlineCard gates quick approve/deny verbs to approval/review/endorsement");
assert.ok(!app.includes('<div class="needs-item appr-hist-row"'), "needsView does not duplicate card header above card(i)");

console.log("wave-a check passed");
