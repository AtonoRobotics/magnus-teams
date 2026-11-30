// What each person keeps of a shared project, as the UI draws it: deleted
// conversations off the rail, a deleted message's place, deleting
// one's own message, the people page's rules (add, remove, leave, delete),
// the Admin › People › Workspaces list, and the pop-ups with what they say.
import assert from "node:assert/strict";
import { readAppBundle } from "./app-bundle.mjs";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const calls = [], told = [], store = {};
const body = { children: [], append(el) { this.children.push(el); } };
const sandbox = {
  UI: {}, route: () => {}, esc, voice: { entry: null }, ICONS: new Proxy({}, { get: () => "" }), App: { canReadAloud: true }, enc: encodeURIComponent, $: () => null, $$: () => [], paint: () => true, when: t => (t ? "now" : ""), firstLine: s => String(s || "").split("\n")[0],
  icon: k => `<svg data-icon="${k}"></svg>`, chip: st => `<span class="chip">${st}</span>`, statusLineSlot: (t, cls) => `<span class="${cls}">${t.status_line}</span>`, toast: () => {}, ask: async () => true, kb: n => `${n} B`,
  Magnus: { kind: "web", notifyPermission: () => "granted", notify: (t, b) => told.push([t, b]) },
  Compose: { markdown: s => `<p>${esc(s)}</p>`, maskedText: s => esc(s) },
  api: async (m, p, b) => { calls.push([m, p, b]); return {}; },
  localStorage: { getItem: k => store[k] ?? null, setItem: (k, v) => { store[k] = String(v); } },
  document: { addEventListener: () => {}, hidden: false, hasFocus: () => false, body },
  location: { hash: "#/inbox", origin: "https://server", pathname: "/" }, setTimeout: () => 0, clearTimeout: () => {}, console,
};
sandbox.globalThis = sandbox;
const files = ["server.js", "message-controls.js", "chat-view.js", "chat-composer.js", "shared.js", "shared-chat.js", "shared-conversation.js", "coedit.js", "shared-knowledge.js", "shared-command.js", "shared-people.js", "notices.js", "admin-workspaces.js"].map(f => readFileSync(join(here, "../ui", f), "utf8"));
vm.runInNewContext(`${files.join("\n")}\nglobalThis.Magnus = Object.assign(globalThis.Magnus || {}, { api: (m, p, b) => api(m, p, b) });\nglobalThis.__x = { Shared, Notices, ChatView };`, sandbox);

// An item as the server sends it (crates/magnus/src/chat_entry.rs): the personal
// chat's entry, its files as file entries, work no message carries as a `tasks` entry.
const served = m => { const files = m.files || String(m.text || "").split("\n").filter(l => l.startsWith("📎 ")).map(l => l.slice(2).trim()).map(name => ({ id: name, name })); const kind = m.kind || (m.deleted ? "deleted" : !String(m.sender).startsWith("agent:") ? "message" : m.text ? "answer" : "tasks"); return kind === "tasks" && m.work ? { ...m, kind, files, work: undefined, tasks: [m.work], from_run: m.work.task_id } : { ...m, kind, files, text: String(m.text || "").split("\n").filter(l => !l.startsWith("📎 ")).join("\n"), task_id: m.task_id ?? m.task, for: m.for ?? (kind === "answer" && m.requester ? m.requester[0].toUpperCase() + m.requester.slice(1) : undefined) }; };
const { Shared, Notices, ChatView } = sandbox.__x;

const home = {
  id: "w", name: "Alpha", role: "owner", me: "sam", me_name: "Sam", agent: { id: "agent:sam", name: "Sam's Magnus", mention: "Magnus" }, computer: null,
  members: [{ id: "sam", name: "Sam", role: "owner", online: true }, { id: "dana", name: "Dana", role: "member", online: true }, { id: "leo", name: "Leo", role: "member", online: false }],
  channels: [
    { id: "c1", name: "general", project: null, mode: "mentions", notify: "all", unread: 0, mentions: 0, direct: null },
    { id: "c2", name: "random", project: null, mode: "mentions", notify: "all", unread: 2, mentions: 0, direct: null },
    { id: "d1", name: "", project: null, mode: "mentions", notify: "all", unread: 0, mentions: 0, direct: { people: ["dana", "sam"], agent: false }, deleted: true },
  ],
  projects: [],
};
Shared.home = home; Shared.ws = "w";

// Opening a shared project skips deleted conversations. Nothing is put away
// any more (2026-11-29-conversations-are-not-archived): an older server's
// archived flag hides nothing.
assert.equal(sandbox.firstChannel({ ...home, channels: [{ ...home.channels[1], archived: true }] }), "c2", "an archived flag still hides a conversation");
assert.equal(sandbox.firstChannel({ ...home, channels: [home.channels[2], home.channels[0]] }), "c1", "a shared project opened on a deleted conversation");
assert.equal(sandbox.sharedDeepLinkPanel({ kind: "people" }), "shared:settings", "legacy #/shared/:ws/people deep link opens shared settings Canvas");

// A deleted message keeps its place only where it has replies; one's own
// message can be deleted, someone else's cannot (by a member: the project's owner
// moderates a channel). Each is drawn by the one chat view (chat-view.js).
const channelState = { ws: "w", channel: "c1", view: { messages: [], names: {} }, files: {}, pinsOnly: false, whispers: [], hidden: new Set(), unreadAtOpen: 0 };
const messageHtml = (m, thread = null) => ChatView.item(sandbox.sharedEntry(served(m), sandbox.sharedReader(channelState, thread)), { conv: sandbox.sharedConversation(channelState, thread), ui: { editing: null, sharing: null } });
const gone = messageHtml({ id: "m1", sender: "dana", text: "", thread: null, at: "", deleted: true, replies: 2 });
assert.match(gone, /This message was deleted\.[^]*2 replies/);
assert.doesNotMatch(gone, /data-react|data-msg-act/, "a deleted message offers actions");
// Who may delete is the server's to say (crates/magnus/src/shared/may.rs,
// held in member_view_tests.rs); the controls follow what it says.
const M = words => Object.fromEntries(["edit", "retry", "feedback", "share", "save", "task", "pin", "delete"].map(k => [k, words.split(" ").includes(k)]));
assert.match(messageHtml({ id: "m2", sender: "sam", text: "mine", thread: null, at: "", may: M("edit share save task pin delete") }), /data-msg-act="delete"/, "a message the server lets me delete offers no Delete");
assert.doesNotMatch(messageHtml({ id: "m3", sender: "dana", text: "hers", thread: null, at: "", may: M("share save task pin") }), /data-msg-act="delete"/, "a message the server does not let me delete offers Delete");

// Pure peer Project Settings: no role dropdowns, its owner removes members
// and deletes the project and leaves only by handing it on, a member
// leaves, and server people appear as 1-click suggestion chips.
const page = sandbox.sharedPeopleHtml(home, [{ id: "kim", name: "Kim" }]);
const of = id => page.split(`data-member="${id}"`)[1].split("</div>")[0];
assert.doesNotMatch(of("sam"), /data-remove|data-role/, "the owner is offered to remove themselves");
assert.match(of("sam"), /Owner/, "the owner is not shown as the owner");
assert.match(of("dana"), /data-remove/);
assert.match(of("leo"), /data-remove/);
assert.doesNotMatch(page, /data-role|data-add-role|admin/i, "retired role dropdowns, an admin, or Shared Apps still appear");
assert.match(page, /data-hand-on/, "the owner cannot hand the project on to leave");
assert.doesNotMatch(page, /data-leave/, "the only owner is offered to leave without handing it on");
assert.match(page, /data-quick-add="kim"[^>]*>\+ Kim/, "people on the server are not offered as 1-click chips");
assert.match(page, /data-delete-workspace/, "the owner cannot delete the shared project");
const danas = sandbox.sharedPeopleHtml({ ...home, role: "member", me: "dana" }, []);
assert.match(danas, /data-leave/, "a member cannot leave from the Danger Zone");
assert.doesNotMatch(danas, /data-delete-workspace|data-remove|data-hand-on/, "a member is offered to delete the shared project, remove someone or hand it on");

// Admin › People › Shared projects: read-only names and counts only, zero admin toggles or mutation controls.
const ws = sandbox.adminWorkspacesHtml([{ id: "w", name: "Alpha", channels: 3, members: 2 }]);
assert.match(ws, /Shared projects/);
assert.match(ws, /Alpha[^]*2 people · 3 conversations/);
assert.doesNotMatch(ws, /data-ws-add|data-ws-remove|data-ws-delete|data-ws-role/, "a Magnus admin is offered admin toggles or workspace mutation controls");

// Pop-ups: who and where; the system's notification never says what a
// message says; nothing twice; and not what the person is looking at.
const n = { id: "m9", kind: "direct", workspace: "w", workspace_name: "Alpha", channel: "d1", channel_name: "", direct: ["dana"], thread: null, sender: "dana", at: "", preview: "the code is 4471" };
const shown = sandbox.noticeWords(n, { dana: "Dana" });
assert.deepEqual([shown.title, shown.body, shown.system, shown.href], ["Dana", "the code is 4471", "sent you a message", "#/shared/w/c/d1"]);
const mention = sandbox.noticeWords({ ...n, kind: "mention", direct: null, channel: "c1", channel_name: "general", thread: "m1" }, { dana: "Dana" });
assert.deepEqual([mention.title, mention.system, mention.href], ["Dana mentioned you", "in #general, Alpha", "#/shared/w/c/c1/t/m1"]);
for (const kind of ["direct", "mention", "message", "answer"]) assert.doesNotMatch(sandbox.noticeWords({ ...n, kind }, {}).system, /4471/, `a ${kind} told the system what it says`);
// A stand-in for the DOM's elements, enough for popup(): each knows its parent.
let box = null;
sandbox.document.createElement = tag => {
  const el = { tag, className: "", dataset: {}, attrs: {}, children: [], parent: null, setAttribute(k, v) { this.attrs[k] = v; }, addEventListener() {},
    append(c) { c.parent = this; this.children.push(c); }, get firstElementChild() { return this.children[0]; },
    remove() { if (this.parent) this.parent.children = this.parent.children.filter(c => c !== this); this.parent = null; } };
  return el;
};
body.append = el => { box = el; };
sandbox.$ = sel => sel === "#notices" ? box : null;
const popups = () => (box?.children || []).filter(c => c.className === "notice");
for (let i = 0; i < 5; i++) Notices.show(sandbox.noticeWords({ ...n, id: `m${i}` }, { dana: "Dana" }));
Notices.show(sandbox.noticeWords({ ...n, id: "m4" }, { dana: "Dana" }));
assert.ok(popups().length <= 3, `pop-ups piled up: ${popups().length}`);
assert.equal(told.length, 5, "a notice went to the system twice, or not while the app was in the background");
assert.ok(told.every(([, b]) => b === "sent you a message"));
told.length = 0;
sandbox.document.hasFocus = () => true;
sandbox.location.hash = "#/shared/w/c/d1";
Notices.show(sandbox.noticeWords({ ...n, id: "m7" }, { dana: "Dana" }));
assert.equal(told.length, 0, "the system was told of a message the person is looking at");
sandbox.location.hash = "#/inbox";
Notices.show(sandbox.noticeWords({ ...n, id: "m8" }, { dana: "Dana" }));
assert.equal(told.length, 0, "the system was told while the app is in front");
// Turned off on this device, the system is not told; a browser not yet
// asked is offered the choice from a pop-up, never asked by itself.
sandbox.document.hasFocus = () => false;
Notices.setSystem(false);
Notices.show(sandbox.noticeWords({ ...n, id: "m10" }, { dana: "Dana" }));
assert.equal(told.length, 0, "the system was told with its notifications turned off here");
sandbox.Magnus.notifyPermission = () => "default";
assert.equal(Notices.offer(), true, "a browser not yet asked is not offered system notifications");
assert.equal(Notices.systemOn(), false);
// The shared chat has the personal chat's message controls (owner, 2026-11-13).
const acts = html => [...html.matchAll(/data-msg-act="([a-z-]+)"/g)].map(x => x[1]);
const answer = { id: "agent:t1", sender: "agent:sam", requester: "sam", task: "t1", text: "done", thread: null, at: "", may: M("retry feedback share save task pin delete") };
for (const a of ["copy", "listen", "retry", "branch", "share", "export", "save", "task", "pin", "feedback", "delete"]) assert.ok(acts(messageHtml(answer)).includes(a), `the agent's answer to me offers no ${a}`);
for (const a of ["edit", "copy", "branch", "share", "export", "save", "task", "pin", "delete"]) assert.ok(acts(messageHtml({ id: "m2", sender: "sam", text: "mine", thread: null, at: "", may: M("edit share save task pin delete") })).includes(a), `my message offers no ${a}`);
const theirs = acts(messageHtml({ ...answer, requester: "dana", may: M("share save task pin") }));
assert.ok(!theirs.includes("retry") && !theirs.includes("feedback"), "someone else's answer can be retried or judged by me");
const private_ = acts(messageHtml({ ...answer, private: true, may: M("retry feedback task pin delete") }));
assert.ok(!private_.includes("share") && !private_.includes("save"), "an answer only I may see can be shared or saved for the others");
// They sit under the post as the personal chat's do, not in a toolbar that
// shows only on hover (owner, 2026-11-13: "it did not change at all"): the
// entry is the personal chat's, the message first and its controls after.
const post = messageHtml(answer);
assert.match(post, /^<div class="entry them" data-entry="agent:t1" data-kind="answer"><div class="msg magnus"[^]*<div class="msg-actions small"[^]*<\/div>$/, "a post's controls are not under it, as the personal chat's are");
// A post with no words, a work card, can still be reacted to and replied to.
const card = messageHtml({ id: "m9", sender: "agent:dana", requester: "dana", text: "", thread: null, at: "", work: { task_id: "t9", requester: "dana", status: "running", steps: 0, doing: null, title: "x", long: false, thread: null, waiting_on: null } });
assert.ok(card.includes("data-reply") && card.includes('data-react="'), "a work card cannot be reacted to or replied to");
// The reactions menu is a row, and says so, so Left and Right move along it.
assert.match(post, /class="action-menu reactions"[^>]*aria-orientation="horizontal"/, "the reactions row does not say it is a row");
assert.match(readAppBundle(), /aria-orientation"\) === "horizontal"/, "menus ignore a row's orientation");
assert.ok(!post.includes("tm-actions") && !readFileSync(join(here, "../ui/shared.css"), "utf8").includes(".tm-actions"), "a post's controls hide in a hover toolbar");
console.log("shared own ok");
