// A result's evidence (spec rev 147, Evidence comes from the record): what
// was done with what the server read back, the sources, and what was not
// done, as evidence.js draws it. A read-back that did not match never reads
// as done; text from the record is escaped.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = name => readFileSync(join(here, "../ui", name), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const sandbox = { esc, enc: encodeURIComponent, when: t => String(t) };
sandbox.globalThis = sandbox;
vm.runInNewContext(ui("evidence.js"), sandbox);

const sent = {
  call_id: "c1", tool: "mail__send", what: "Send in Mail, to bob@corp.example", to: ["bob@corp.example"], at: "2026-11-12T10:00:00Z",
  read_back: { call_id: "c1", tool: "mail__send", read: "get_message", found: { subject: "Q3" }, matches: true, note: "Read back with get_message: it matches what was done." },
};
const html = sandbox.evidenceSection({ evidence: {
  receipts: [sent],
  sources: [{ claim: "Revenue was <b>41.7M</b>", call_id: "c0", tool: "files__read", at: "q3.xlsx" }],
  not_done: [{ call_id: "c2", tool: "crm__update", status: "read_back_differs", what: "it does not match (status differs)" }],
} });
assert.match(html, /data-receipt="c1"/, "the receipt is not shown");
assert.match(html, /data-read-back="matches"/, "the read-back is not shown with the receipt");
assert.match(html, /data-sources/, "the sources are not shown");
assert.ok(!html.includes("<b>41.7M</b>"), "a claim's text was not escaped");
assert.match(html, /data-not-done[\s\S]*Checked afterwards: not done/, "a read-back that differs reads as done");

assert.equal(sandbox.evidenceSection({}), "", "a task with no evidence shows something");
assert.equal(sandbox.evidenceSection({ evidence: { receipts: [], sources: [], not_done: [] } }), "");

assert.match(ui("index.html"), /<script src="evidence\.js"><\/script>/, "the page does not load evidence.js");
console.log("evidence-check: ok");

// A finished answer leaves a single compact line linking to the right-side
// task panel and the full human-readable task page; its words are escaped.
const work = sandbox.answerWork({ id: "a:t1", task_id: "t1", steps: [
  { doing: "Search messages in Microsoft", state: "done" },
  { doing: "Move <b>message</b>", state: "failed" },
], evidence: { receipts: [sent], not_done: [], sources: [] } });
assert.match(work, /class="answer-work-line" data-work-state="failed" data-key="work:a:t1"/);
assert.match(work, /data-open="task:t1"[\s\S]*Search messages in Microsoft[\s\S]*2 steps · 1 didn&#39;t work · Checked/);
assert.match(work, /class="answer-work-page" href="#\/task\/t1">Full steps →<\/a>/);
assert.ok(!work.includes("<b>message</b>"), "a step's words are not escaped");
assert.ok(!work.includes("mail__send"), "a tool's name shows");
assert.equal(sandbox.answerWork({ id: "a:t2", steps: [] }), "");

// Repeated consecutive operations collapse into an expandable group.
const grouped = sandbox.stepItems([
  { doing: "Read message in Google", state: "done" },
  { doing: "Read message in Google", state: "done" },
  { doing: "Update page in Notion", state: "running" },
]);
assert.match(grouped, /class="step-group"[\s\S]*Read message in Google[\s\S]*class="step-count">2<\/span>/);
assert.match(grouped, /Update page in Notion/);

// A working turn's live strip updates in place and only redraws when changed.
const slot = sandbox.liveStepsSlot("t3", [{ doing: "Reading a page", state: "running" }]);
assert.match(slot, /class="live-work" data-live-work="t3"/);
assert.match(slot, /data-steps-live="t3"/);
const el = { dataset: { stepsLive: "t3" }, innerHTML: "", _html: undefined, closest: () => null };
const fakeRoot = { querySelectorAll: sel => sel === "[data-steps-live]" ? [el] : [] };
sandbox.liveSteps(fakeRoot);
assert.match(el.innerHTML, /Reading a page/);
el.innerHTML = "kept";
sandbox.liveSteps(fakeRoot);
assert.equal(el.innerHTML, "kept", "an unchanged slot was redrawn");

// A read-back's reason is in plain words: the server's note names tools.
const unread = sandbox.evidenceSection({ evidence: { receipts: [{ call_id: "c9", tool: "mail__send", what: "Send in Mail", read_back: { call_id: "c9", tool: "mail__send", read: null, matches: null, note: "Not read back: mail has no way set up to read mail__send back." } }], sources: [], not_done: [] } });
assert.match(unread, /Not checked afterwards[\s\S]*This app has no way set up to check it\./);
assert.ok(!unread.includes("mail__send") && !unread.includes("Not read back"), "a read-back note for the model shows");
