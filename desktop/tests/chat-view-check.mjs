// One chat view (chat-view.js) for the personal chat and a shared conversation
// (owner, 2026-11-13: a shared chat is a multi-user version of the single chat
// interface, "Not the same system"). Both conversations meet the view's
// contract and the composer's; the same kinds of item come out as the same
// markup; what several people add is absent with one; and no second
// renderer or composer is left in the shared chat's files.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = name => readFileSync(join(here, "../ui", name), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const sandbox = {
  UI: {}, route: () => {}, esc, voice: { entry: null }, ICONS: new Proxy({}, { get: () => "" }), App: { canReadAloud: true }, enc: encodeURIComponent, $: () => null, $$: () => [], paint: () => true,
  when: t => (t ? "at" : ""), firstLine: s => String(s || "").split("\n")[0], icon: k => `<svg data-icon="${k}"></svg>`, chip: st => `<span class="chip">${st}</span>`,
  statusLineSlot: (t, cls) => `<span class="${cls}">${t.status_line}</span>`, filePreview: f => `<div class="fprev">${esc(f.name)}</div>`, shownFrame: () => "", entry: e => `<div data-personal-only="${e.kind}"></div>`,
  toast: () => {}, ask: async () => true, Magnus: {}, Compose: { markdown: s => `<p>${esc(s)}</p>`, maskedText: s => esc(s) }, api: async () => ({}),
  document: { addEventListener: () => {} }, location: { hash: "" }, setTimeout, clearTimeout, console,
};
sandbox.globalThis = sandbox;
const files = ["server.js", "message-controls.js", "chat-view.js", "chat-composer.js", "personal-chat.js", "shared.js", "shared-chat.js", "shared-conversation.js"].map(ui);
vm.runInNewContext(`${files.join("\n")}\nglobalThis.Magnus = Object.assign(globalThis.Magnus || {}, { api: (m, p, b) => api(m, p, b) });\nglobalThis.__x = { ChatView, Shared };`, sandbox);

// An item as the server sends it (crates/magnus/src/chat_entry.rs): the personal
// chat's entry, its files as file entries, work no message carries as a `tasks` entry.
const served = m => { const files = m.files || String(m.text || "").split("\n").filter(l => l.startsWith("📎 ")).map(l => l.slice(2).trim()).map(name => ({ id: name, name })); const kind = m.kind || (m.deleted ? "deleted" : !String(m.sender).startsWith("agent:") ? "message" : m.text ? "answer" : "tasks"); return kind === "tasks" && m.work ? { ...m, kind, files, work: undefined, tasks: [m.work], from_run: m.work.task_id } : { ...m, kind, files, text: String(m.text || "").split("\n").filter(l => !l.startsWith("📎 ")).join("\n"), task_id: m.task_id ?? m.task, for: m.for ?? (kind === "answer" && m.requester ? m.requester[0].toUpperCase() + m.requester.slice(1) : undefined) }; };
const { ChatView, Shared } = sandbox.__x;
Shared.home = { id: "w", role: "member", me: "sam", me_name: "Sam", agent: { id: "agent:sam", name: "Sam's Magnus", mention: "Magnus" }, members: [{ id: "sam", name: "Sam" }, { id: "dana", name: "Dana" }], channels: [{ id: "c1", name: "general", direct: null }], projects: [] };
const state = { ws: "w", channel: "c1", view: { messages: [], names: {} }, files: {}, pinsOnly: false, whispers: [], hidden: new Set(), unreadAtOpen: 0, typedAt: 0 };

// The contract: each conversation says where its items come from, what a
// message is to its controls, what the viewer may do and what each control
// does; each composer, where files and messages go.
const personal = sandbox.personalChat("th1"), shared = sandbox.sharedConversation(state, null), thread = sandbox.sharedConversation(state, "m1");
for (const [label, conv] of [["the personal chat", personal], ["a shared conversation", shared], ["a shared thread", thread]]) {
  for (const k of ["load", "describe", "caps", "actions"]) assert.equal(typeof conv[k], "function", `${label} has no ${k}`);
}
for (const [label, c] of [["the personal chat", sandbox.personalComposer()], ["a shared conversation", sandbox.sharedComposer(state, null)]]) {
  for (const k of ["upload", "send", "refresh"]) assert.equal(typeof c[k], "function", `${label}'s composer has no ${k}`);
}
// A conversation of several people names them; the personal chat does not.
assert.ok(!ChatView.several(personal) && ChatView.several(shared), "who is in a conversation is read wrongly");

const draw = (conv, e) => ChatView.item(e, { conv, ui: { editing: null, sharing: null, people: [] } });
const skeleton = html => html.replace(/<svg[^]*?<\/svg>/g, "").replace(/>[^<]*</g, "><").replace(/ (title|aria-label|data-tooltip|data-voice-entry|id|aria-controls|data-menu|data-entry|data-task)="[^"]*"/g, "");
const reader = sandbox.sharedReader(state, null);

// One's own message: the same entry, bubble and controls in both.
const mine = draw(personal, { id: "e1", kind: "message", text: "Hello", at: "t" });
const mineShared = draw(shared, sandbox.sharedEntry(served({ id: "m1", sender: "sam", text: "Hello", thread: null, at: "t" }), reader));
assert.match(mine, /^<div class="entry me"[^>]*><div class="msg me"><div class="small faint byline"><span class="by-who">You<\/span><span class="by-meta"> · at<\/span><\/div><div class="msg-body"><p>Hello<\/p><\/div><\/div>/, "the personal chat's own message changed");
assert.match(mineShared, /^<div class="entry me"[^>]*><div class="msg me"><div class="small faint byline"><span class="shared-avatar"[^]*<\/span><span class="by-who">You<\/span><span class="by-meta"> · at<\/span><\/div><div class="msg-body"><p>Hello<\/p><\/div><\/div>/, "a shared message of one's own is not the personal chat's");
assert.equal(skeleton(mineShared.replace(/<span class="shared-avatar"[^]*?<\/span>/, "")).replace(/<div class="msg-actions[^]*$/, ""), skeleton(mine).replace(/<div class="msg-actions[^]*$/, ""), "one's own message is drawn two ways");

// Magnus's answer: the same, with the requester named in a shared chat.
const answer = draw(personal, { id: "e2", kind: "answer", text: "Done", at: "t", task_id: "t1" });
const answerShared = draw(shared, sandbox.sharedEntry(served({ id: "a1", sender: "agent:dana", requester: "dana", task: "t1", text: "Done", thread: null, at: "t" }), reader));
assert.match(answer, /^<div class="entry them"[^>]*><div class="msg magnus" data-answer data-task="t1"><div class="small faint byline"><span class="by-who">Magnus<\/span><span class="by-meta"> · at<\/span><\/div><div class="answer-body"><p>Done<\/p><\/div><\/div><div class="msg-actions small"/, "the personal chat's answer changed");
assert.match(answerShared, /^<div class="entry them"[^>]*><div class="msg magnus" data-answer data-task="t1"><div class="small faint byline">[^]*<span class="by-who">Dana&#39;s Magnus<\/span><span class="by-meta"> · at<\/span><\/div><div class="answer-body"><p>Done<\/p><\/div><\/div><div class="msg-actions small"/, "a shared answer is not the personal chat's");
// Both answers' controls are the one module's row and menu.
for (const html of [answer, answerShared]) assert.match(html, /class="icon menu-trigger" data-menu="message-menu-/, "an answer's controls are not the one row and menu");

// Work: the personal chat's task row, in a shared chat the requester named.
const taskRow = ChatView.workRow({ id: "t1", status: "running", icon: "working", pill: "", title: "Plan", sub: "", href: "#/task/t1" });
const sharedRow = draw(shared, sandbox.sharedEntry(served({ id: "w1", sender: "agent:dana", requester: "dana", text: "", thread: null, at: "", work: { task_id: "t1", requester: "dana", status: "running", steps: 0, doing: null, title: "Plan", long: false, thread: null, waiting_on: null } }), reader));
assert.match(taskRow, /^<li class="tcard" data-chat-task="t1" data-status="running"><a class="rg-row"/);
assert.match(sharedRow, /<div class="reqgroup chatcard" data-chat-work="t1"><ul class="rg-rows"><li class="tcard" data-chat-task="t1" data-status="running"><div class="rg-row"/, "shared work is not the personal chat's task row");

// What only the personal chat has (its cards) goes to its own drawing.
assert.match(draw(personal, { id: "e3", kind: "suggestion_card" }), /data-personal-only="suggestion_card"/);
// Mentions are marked only where there are people to mention.
assert.doesNotMatch(draw(personal, { id: "e4", kind: "message", text: "mail @dana", at: "" }), /class="mention"/, "the personal chat marks mentions");
assert.match(draw(shared, sandbox.sharedEntry(served({ id: "m4", sender: "dana", text: "hi @Sam", thread: null, at: "" }), reader)), /class="mention">@Sam/);
// The word after a name is not part of it unless someone has both.
assert.match(draw(shared, sandbox.sharedEntry(served({ id: "m5", sender: "sam", text: "@Magnus Plan the launch", thread: null, at: "" }), reader)), /<span class="mention">@Magnus<\/span> Plan the launch/, "the word after a mention was taken into it");
Shared.home.members.push({ id: "ds", name: "Dana Smith" });
assert.match(draw(shared, sandbox.sharedEntry(served({ id: "m6", sender: "sam", text: "ask @Dana Smith", thread: null, at: "" }), reader)), /<span class="mention">@Dana Smith<\/span>/, "a two-word name is not one mention");
Shared.home.members.pop();

// The server says what an item is and what it carries; the app does not guess.
const told = sandbox.sharedEntry({ id: "a2", kind: "answer", sender: "agent:sam", text: "", files: [{ id: "plan.pdf", name: "plan.pdf" }], thread: null, at: "" }, reader);
assert.equal(told.kind, "answer", "the app guessed an item's kind");
assert.deepEqual(JSON.parse(JSON.stringify(told.files)), [{ id: "plan.pdf", name: "plan.pdf" }], "the app did not take the server's files");
// Work the agent began itself comes as the personal chat's `tasks` entry,
// its row a personal task row; the chat view draws it as the work card.
const began = sandbox.sharedEntry({ id: "work:t5", kind: "tasks", sender: "agent:dana", requester: "dana", text: "", thread: null, at: "", from_run: "t5",
  tasks: [{ task_id: "t5", title: "Following up", text: "Following up", status: "running", waiting_on: null, status_line: null, requester: "dana", steps: 1, doing: null, long: false, thread: null }] }, reader);
assert.equal(began.kind, "work", "a tasks entry from the shared chat is not drawn as the work card");
assert.equal(began.work?.id, "t5", "a tasks entry's row is not the work row");

// What a conversation has beside its items is the server's `caps`: the view
// draws names, reactions, threads and typing from them, not from which
// hooks a conversation happens to have.
const quiet = { ...state, view: { messages: [], names: {}, typing: ["Dana"], caps: { several: false, reactions: false, pins: false, threads: false, whisper: false, typing: false } } };
const told1 = sandbox.sharedConversation(quiet, null);
assert.ok(!ChatView.several(told1), "a conversation the server says has one person is drawn with several");
const quietHtml = draw(told1, sandbox.sharedEntry(served({ id: "m9", sender: "dana", text: "hi", thread: null, at: "" }), reader));
assert.doesNotMatch(quietHtml, /data-react|data-reply|shared-avatar/, "reactions, threads or names drawn where the server says there are none");
assert.equal(told1.status({}), "", "who is typing shows where the server says it does not");
const loud = { ...quiet, view: { ...quiet.view, caps: { several: true, reactions: true, pins: true, threads: true, whisper: true, typing: true } } };
const told2 = sandbox.sharedConversation(loud, null);
assert.ok(ChatView.several(told2));
assert.match(draw(told2, sandbox.sharedEntry(served({ id: "m9", sender: "dana", text: "hi", thread: null, at: "" }), reader)), /data-react[^]*data-reply/, "a channel's reactions and threads are not drawn");
assert.match(told2.status({}), /Dana is typing/);
// An older server sends no caps: a channel is still a conversation of several.
assert.ok(ChatView.several(shared), "a channel from a server that sends no caps lost its people");

// Renamed attributes stay gone: a whisper's Share is not the message control's.
for (const f of ["chat-view.js", "message-controls.js", "chat-composer.js", "personal-chat.js", "shared-chat.js", "shared-conversation.js"]) {
  assert.doesNotMatch(ui(f), /data-share[=\]"]|data-shared-download|dataset\.share\b|dataset\.sharedDownload/, `${f} still uses a renamed attribute`);
}

// The one view and the one composer: no shared copy of either is left.
for (const f of ["shared-chat.js", "shared-conversation.js"]) {
  const src = ui(f);
  assert.doesNotMatch(src, /<article|class="tm[ "-]|<textarea|<form/, `${f} still draws its own messages or composer`);
}
assert.doesNotMatch(ui("shared.css"), /\.tm\b|\.tm-|shared-composer|shared-mentions/, "the shared chat's own chat styles are still there");
for (const f of ["chat-view.js", "chat-composer.js", "personal-chat.js", "shared-conversation.js"]) assert.match(ui("index.html"), new RegExp(`<script src="${f}"></script>`), `the page does not load ${f}`);
assert.doesNotMatch(ui("app.js"), /function wireComposer|function msgActions|case "message": return|case "answer": return/, "app.js keeps a second chat view");

// Editing a message hides the hover action bar and renders the spacious edit box.
const editingHtml = ChatView.item(
  sandbox.sharedEntry(served({ id: "m-edit", sender: "sam", text: "original text", thread: null, at: "", may: { edit: true } }), reader),
  { conv: shared, ui: { editing: "m-edit", sharing: null, people: [] } }
);
assert.match(editingHtml, /class="msg me editing"[^]*class="edit-actions row small"[^]*data-msg-act="edit-cancel"[^]*data-msg-act="edit-send"/, "editing box missing structured actions");
assert.doesNotMatch(editingHtml, /class="msg-actions/, "hover action bar still rendered while editing");
console.log("chat view ok");
