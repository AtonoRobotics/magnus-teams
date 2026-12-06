// The message controls both chats share (message-controls.js): which a
// message has, by who wrote it, who asked, what only its requester may see,
// and the viewer's role; how they are drawn; and that a chosen control runs
// its surface's adapter, for the personal chat and a shared conversation alike.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const MessageControls = createRequire(import.meta.url)(join(here, "../ui/message-controls.js"));
const { controls, html, run } = MessageControls;
const acts = list => list.map(c => (c.primary ? `*${c.act}` : c.act)).join(" ");

// Which controls, as a table: [what, message, caps, expected]. What the
// viewer may do comes from the server (`may`, decided once in
// crates/magnus/src/shared/may.rs and chat_entry.rs); here it is drawn. A `*`
// marks those at hand; the rest are in the menu, in this order.
const M = words => Object.fromEntries(["edit", "retry", "feedback", "share", "save", "task", "pin", "delete"].map(k => [k, words.split(" ").includes(k)]));
const personal = { canReadAloud: true };
const shared = { canReadAloud: true };
const table = [
  ["personal: my message", { mine: true, may: M("edit share save task delete") }, personal, "*edit copy branch share export-docx export-pdf export save task delete"],
  ["personal: Magnus's answer", { agent: true, readable: true, may: M("retry feedback share save task delete") }, personal, "*copy *listen retry branch share export-docx export-pdf export save task feedback delete"],
  ["personal: Magnus's answer, being read", { agent: true, readable: true, may: M("retry feedback share save task delete") }, { ...personal, reading: true }, "*copy *hush retry branch share export-docx export-pdf export save task feedback delete"],
  ["personal: a task's result, nothing to read aloud", { agent: true, may: M("feedback share save task delete") }, { canReadAloud: false }, "*copy branch share export-docx export-pdf export save task feedback delete"],
  ["shared: my message", { mine: true, may: M("edit share save task pin delete") }, shared, "*edit copy branch share export-docx export-pdf export save task pin delete"],
  ["shared: someone else's message", { may: M("share save task pin") }, shared, "*copy branch share export-docx export-pdf export save task pin"],
  ["shared: someone else's message, pinned, as its owner", { pinned: true, may: M("share save task pin delete") }, shared, "*copy branch share export-docx export-pdf export save task pin delete"],
  ["shared: the agent's answer to me", { agent: true, readable: true, may: M("retry feedback share save task pin delete") }, shared, "*copy *listen retry branch share export-docx export-pdf export save task pin feedback delete"],
  ["shared: the agent's answer to someone else", { agent: true, readable: true, may: M("share save task pin") }, shared, "*copy *listen branch share export-docx export-pdf export save task pin"],
  ["shared: an answer only I may see", { agent: true, readable: true, may: M("retry feedback task pin delete") }, shared, "*copy *listen retry branch export-docx export-pdf export task pin feedback delete"],
  ["shared: an answer only its requester may see, to me as another", { agent: true, readable: true, may: M("task pin") }, shared, "*copy *listen branch export-docx export-pdf export task pin"],
  ["shared: a guest, someone else's message", { may: M("share") }, shared, "*copy branch share export-docx export-pdf export"],
  ["shared: a guest's own message", { mine: true, may: M("edit share delete") }, shared, "*edit copy branch share export-docx export-pdf export delete"],
  ["no word from the server: nothing but what anyone who sees it may do", { mine: true }, shared, "*copy branch export-docx export-pdf export"],
];
for (const [what, m, caps, want] of table) assert.equal(acts(controls(m, caps)), want, what);
const labels = Object.fromEntries(controls({ agent: true, pinned: true, readable: true, may: M("retry feedback share save task pin delete") }, shared).map(c => [c.act, c.label]));
assert.deepEqual(labels, { copy: "Copy response", listen: "Read aloud", retry: "Retry", branch: "Branch", share: "Share", "export-docx": "Export as Word", "export-pdf": "Export as PDF", export: "Export as Markdown", save: "Save to Files", task: "Make a task", pin: "Unpin", feedback: "Feedback", delete: "Delete message" });
assert.equal(controls({}, shared)[0].label, "Copy message", "a person's message is not a response");

// Drawn: what is at hand as icons, the rest in the menu, the surface's own
// controls first, and read-aloud tied to its entry.
const drawn = html("menu-1", controls({ agent: true, readable: true, may: M("delete") }, personal), { voiceEntry: "e1", lead: '<button data-reply></button>' });
assert.match(drawn, /^<div class="msg-actions small" role="group" aria-label="Message actions"><button data-reply><\/button><button class="icon" data-msg-act="copy"/);
assert.match(drawn, /data-msg-act="listen" data-voice-entry="e1"/);
assert.match(drawn, /<div id="menu-1" class="action-menu" role="menu" aria-label="More message actions" hidden><button role="menuitem" tabindex="-1" data-msg-act="branch">Branch<\/button>/);
assert.doesNotMatch(drawn.split('class="action-menu"')[1], /data-msg-act="copy"/, "a control at hand is in the menu too");
assert.match(MessageControls.shareRow("share-1", [{ id: "mo", name: "M<o" }]), /<select id="share-1" data-share-to><option value="mo">M&#60;o<\/option><\/select>[^]*data-msg-act="share-send"[^]*data-msg-act="share-cancel"/);

// Run: each action is its adapter's method, for either surface.
const fake = names => {
  const called = [];
  const adapter = Object.fromEntries(names.map(n => [n, function () { called.push(n); assert.equal(this, adapter); return n; }]));
  return { adapter, called };
};
const surfaces = {
  personal: ["copy", "edit", "editCancel", "editSend", "retry", "branch", "share", "shareCancel", "shareSend", "export", "exportDocx", "exportPdf", "save", "listen", "hush", "task", "delete"],
  shared: ["copy", "edit", "retry", "branch", "share", "shareCancel", "shareSend", "export", "exportDocx", "exportPdf", "save", "listen", "hush", "task", "pin", "delete"],
};
for (const [surface, names] of Object.entries(surfaces)) {
  const offered = new Set(table.filter(([what]) => what.startsWith(surface)).flatMap(([, m, caps]) => controls(m, caps).map(c => c.act)).filter(a => a !== "feedback"));
  for (const act of [...offered, "share-send", "share-cancel"]) {
    const { adapter, called } = fake(names);
    assert.equal(await run(act, adapter), MessageControls.method(act), `${surface}: ${act} did not run its method`);
    assert.deepEqual(called, [MessageControls.method(act)], `${surface}: ${act}`);
  }
  const { adapter, called } = fake(names);
  assert.equal(await run("nothing-like-it", adapter), undefined);
  assert.deepEqual(called, [], `${surface}: an unknown action ran something`);
}
assert.equal(MessageControls.method("edit-send"), "editSend");

// Feedback: one dialog for both, its verdict and (personal) quick
// reactions, and focus back on the button it came from when it closes.
const body = { kids: [], append(el) { this.kids.push(el); } };
const focused = [];
const element = () => {
  const el = { attrs: {}, kids: [], setAttribute(k, v) { this.attrs[k] = v; }, append(c) { this.kids.push(c); }, remove() { body.kids = body.kids.filter(x => x !== el); },
    showModal() { el.open = true; }, close() { el.open = false; el.onclose?.(); } };
  return el;
};
globalThis.document = { createElement: element, body };
globalThis.verdictBar = (task, v) => `<div class="verdict" data-verdict-for="${task}">${v ? v.verdict : ""}</div>`;
const trigger = { focus: o => focused.push(o) };
const reacted = [];
const d = await run("feedback", { feedback: async () => ({ task: "t1", verdict: { verdict: "good" }, reaction: "great", react: async a => reacted.push(a), focus: () => trigger }) });
assert.ok(d.open && body.kids.includes(d), "the dialog did not open");
assert.match(d.innerHTML, /^<h2>Feedback<\/h2><div class="verdict" data-verdict-for="t1">good<\/div><div class="row"><button data-feedback-react="great" aria-pressed="true">/);
const target = sel => ({ closest: s => (s === sel ? { dataset: { feedbackReact: "annoying" } } : null) });
await d.onclick({ target: target("[data-feedback-react]") });
assert.deepEqual(reacted, ["annoying"]);
assert.ok(!d.open && !body.kids.includes(d), "a reaction did not close the dialog");
assert.deepEqual(focused, [{ preventScroll: true }], "focus did not go back to where the dialog was opened from");
const t = await run("feedback", { feedback: () => ({ task: "t2", focus: () => trigger }) });
assert.doesNotMatch(t.innerHTML, /data-feedback-react/, "the shared chat's dialog offers the personal chat's reactions");
await t.onclick({ target: target("[data-close-feedback]") });
assert.equal(focused.length, 2, "closing the shared chat's dialog lost focus");

// The shared chat runs them through the server's routes for Share, Save to
// Files and Retry, which keep the workspace's rules.
const calls = [];
let redrawn = 0;
const sandbox = {
  UI: {}, route: () => {}, esc: s => String(s ?? ""), voice: { entry: null }, ICONS: new Proxy({}, { get: () => "" }), App: { canReadAloud: true }, enc: encodeURIComponent,
  $: () => ({ value: "dana" }), $$: () => [], paint: () => true, when: () => "", firstLine: s => String(s || "").split("\n")[0], icon: () => "", toast: () => {}, ask: async () => true,
  Magnus: {}, Compose: { markdown: s => s, maskedText: s => s }, CSS: { escape: s => s },
  Panel: { what: "shared:settings" }, drawPanel: () => { redrawn++; },
  api: async (m, p, b) => { calls.push([m, p, b]); return {}; },
  document: { addEventListener: () => {} }, location: { hash: "" }, setTimeout, clearTimeout, console,
};
sandbox.globalThis = sandbox;
const files = ["server.js", "message-controls.js", "chat-view.js", "personal-chat.js", "shared.js", "shared-chat.js", "shared-conversation.js", "coedit.js", "shared-knowledge.js"].map(f => readFileSync(join(here, "../ui", f), "utf8"));
vm.runInNewContext(`${files.join("\n")}\nglobalThis.Magnus = Object.assign(globalThis.Magnus || {}, { api: (m, p, b) => api(m, p, b) });\nglobalThis.__x = { Shared, SharedChat, MessageControls };`, sandbox);

// An item as the server sends it (crates/magnus/src/chat_entry.rs): the personal
// chat's entry, its files as file entries, work no message carries as a `tasks` entry.
const served = m => { const files = m.files || String(m.text || "").split("\n").filter(l => l.startsWith("📎 ")).map(l => l.slice(2).trim()).map(name => ({ id: name, name })); const kind = m.kind || (m.deleted ? "deleted" : !String(m.sender).startsWith("agent:") ? "message" : m.text ? "answer" : "tasks"); return kind === "tasks" && m.work ? { ...m, kind, files, work: undefined, tasks: [m.work], from_run: m.work.task_id } : { ...m, kind, files, text: String(m.text || "").split("\n").filter(l => !l.startsWith("📎 ")).join("\n"), task_id: m.task_id ?? m.task, for: m.for ?? (kind === "answer" && m.requester ? m.requester[0].toUpperCase() + m.requester.slice(1) : undefined) }; };
const { Shared, SharedChat } = sandbox.__x;
Shared.home = { me: "sam", role: "member", agent: { id: "agent:sam", name: "Sam's Magnus", mention: "Magnus" }, members: [{ id: "sam", name: "Sam" }, { id: "dana", name: "Dana" }], channels: [{ id: "c1" }], projects: [] };
SharedChat.refresh = async () => {};
const state = { ws: "w", channel: "c1", view: { messages: [], names: {} }, files: {} };
const view = { section: {}, ui: { editing: null, sharing: null, people: [] }, draw: async () => {} };
const answer = sandbox.sharedEntry(served({ id: "agent:t1", sender: "agent:sam", requester: "sam", task: "t1", text: "done", at: "" }), sandbox.sharedReader(state, null));
const conv = sandbox.sharedConversation(state, null);
for (const [act, route, body_] of [["save", "save", {}], ["share-send", "share", { person: "dana" }], ["retry", "retry", {}]]) {
  calls.length = 0;
  await sandbox.__x.MessageControls.run(act, conv.actions(answer, view, { disabled: false }, {}));
  assert.deepEqual(JSON.parse(JSON.stringify(calls[0])), ["POST", `/v1/workspaces/w/channels/c1/messages/agent%3At1/${route}`, body_], `${act} did not go to the server`);
}

// Tasks belong to one's own Magnus (may.task is false on shared entries), just as pins belong to shared channels.
await assert.rejects(() => sandbox.sharedTransport(state, sandbox.sharedReader(state, null)).task(answer), /Branch/);
await assert.rejects(() => sandbox.personalTransport("th1").pin(answer), /pinned/);

// One adapter for both conversations, each with its own transport: the two
// transports have the same keys, and every control has an adapter method.
const personalT = sandbox.personalTransport("th1"), sharedT = sandbox.sharedTransport(state, sandbox.sharedReader(state, null));
assert.deepEqual(Object.keys(personalT).sort(), Object.keys(sharedT).sort(), "the two conversations' actions tables differ");
const adapter = sandbox.__x.MessageControls.adapter(answer, view, { disabled: false }, {}, sharedT);
const every = { mine: true, agent: false, readable: true, may: { edit: true, retry: true, feedback: true, share: true, save: true, task: true, pin: true, delete: true } };
for (const c of [...controls(every, { canReadAloud: true }), ...controls({ ...every, mine: false, agent: true }, { canReadAloud: true, reading: true })]) {
  assert.equal(typeof adapter[MessageControls.method(c.act)], "function", `no adapter method for ${c.act}`);
}
for (const a of ["share-send", "share-cancel", "edit-send", "edit-cancel"]) assert.equal(typeof adapter[MessageControls.method(a)], "function", `no adapter method for ${a}`);
// What each delete says is its own: a shared message is gone for everyone,
// and nothing promises it back; a personal one waits in the trash.
assert.match(sharedT.deleting, /for everyone/);
assert.doesNotMatch(sharedT.deleting, /trash|restor|undo/i, "a shared message's delete promises it can be restored");
assert.match(sharedT.deleting, /cannot be brought back/);
assert.match(personalT.deleting, /trash/);
console.log("message controls ok");
