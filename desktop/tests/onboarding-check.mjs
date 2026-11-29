// The onboarding flow (onboarding.js), the welcome conversation's groups
// (welcome.js) and the You page (you.js), run against a small fake page
// (decisions/2026-11-28-onboarding-in-magnus.md).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = f => readFileSync(join(here, "../ui", f), "utf8");
/** Equal as data, whichever realm (the fake page's or this one) made it. */
const same = (a, b, m) => assert.equal(JSON.stringify(a), JSON.stringify(b), m);
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);

const stored = {}, routes = [], opened = [], toasts = [], copied = [], calls = [], listeners = {}, els = {};
/** What the fake server answers, by "METHOD path". */
const answers = {};
const fakeEl = () => ({
  id: "", className: "", innerHTML: "", open: false, handlers: {},
  setAttribute() {}, addEventListener(k, fn) { this.handlers[k] = fn; },
  showModal() { this.open = true; opened.push(this.id); }, close() { this.open = false; },
});
const fields = {};
const app = (name, title, state = "available", extra = {}) => ({ name, title, state, ready: true, for_you: true, ...extra });
let connectors = [app("google-gmail", "Gmail"), app("google-calendar", "Google Calendar"), app("microsoft-outlook", "Outlook"), app("slack", "Slack")];

const call = async (method, path, body) => {
  calls.push([method, path, body]);
  const a = answers[`${method} ${path}`];
  if (a === undefined) throw Object.assign(new Error("Not found"), { status: 404 });
  if (a instanceof Error) throw a;
  return typeof a === "function" ? a(body) : a;
};
const sandbox = {
  esc, enc: encodeURIComponent, UI: {}, Connecting: {}, console,
  setTimeout: (f, _ms) => setTimeout(f, 0),
  icon: k => `<i data-icon="${k}"></i>`,
  tile: c => `<span class="ctile">${esc(c.title)}</span>`,
  stateOf: c => c.state,
  bindConnectorActs: () => {},
  paint: (el, html) => { el.innerHTML = html; return true; },
  route: (re, view) => routes.push([re, view]),
  load: (k, d) => stored[k] ?? d,
  save: (k, v) => { stored[k] = v; },
  location: { hash: "" },
  App: { me: { id: "ann" }, tasks: [], threads: [], schedules: [], inbox: [], prefs: { timezone: "UTC", working_hours: { start: "08:30", end: "16:30" } }, connectors: null },
  Resources: { read: async () => connectors },
  Server: {
    call,
    chat: { send: async b => { calls.push(["chat", b.text]); return { thread: "t-find" }; } },
    account: { totp: async () => ({ timezone_explicit: false }) },
    preferences: { get: async () => sandbox.App.prefs, set: async c => { calls.push(["prefs", c]); return { ...sandbox.App.prefs, ...c }; } },
    memory: { list: async () => ({ memory: memory.slice() }), forget: async id => { calls.push(["forget", id]); } },
  },
  MobileApprove: { approveUrl: () => "https://m.example/#/approve" },
  rule: d => (d.daily_at ? `Daily at ${d.daily_at}` : `Every ${d.every_minutes} minutes`),
  deviceTimezone: () => "Europe/Berlin",
  COMMON_TIMEZONES: ["UTC", "Asia/Tokyo"],
  copyText: async t => { copied.push(t); },
  toast: m => { toasts.push(m); },
  when: t => String(t),
  onLeave: () => {},
  $: sel => fields[sel] || null,
  window: { addEventListener: (k, fn) => { listeners[k] = fn; } },
  document: { body: { appendChild: el => { els[el.id] = el; } }, getElementById: id => els[id] || null, createElement: () => fakeEl() },
};
let memory = [];
sandbox.globalThis = sandbox;
vm.createContext(sandbox);
for (const f of ["explore-ideas.js", "onboarding.js", "welcome.js", "you.js"]) vm.runInContext(ui(f), sandbox, { filename: f });
vm.runInContext("globalThis.Onboarding = Onboarding; globalThis.Welcome = Welcome; globalThis.YouPage = YouPage;", sandbox);
const { Onboarding, Welcome, App } = sandbox;

/** A click on an element carrying `attrs`, as the page's handlers see it. */
const target = attrs => {
  const dataset = Object.fromEntries(Object.entries(attrs).filter(([k]) => k.startsWith("data-")).map(([k, v]) => [k.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase()), v]));
  const t = { dataset, disabled: false, getAttribute: k => attrs[k] };
  t.closest = sel => sel.split(",").some(part => [...part.matchAll(/\[([\w-]+)(?:=([\w-]+))?\]/g)].every(([, k, v]) => k in attrs && (v === undefined || attrs[k] === v)) && /\[/.test(part)) ? t : null;
  return { target: t };
};
const dlg = () => els.onboarding;
const click = attrs => dlg().handlers.click(target(attrs));

// 1. A newcomer sees the flow once; someone with work already does not.
App.tasks = [{ id: "x" }];
await Onboarding.firstRun();
assert.equal(opened.length, 0, "the flow opened for someone who has tasks");
App.tasks = [];
await Onboarding.firstRun();
same(opened, ["onboarding"], "a newcomer did not see the flow");
await Onboarding.firstRun();
assert.equal(opened.length, 1, "the flow opened a second time");
assert.ok(routes.some(([re]) => re.test("#/start")), "Settings' #/start reopens it");
assert.ok(routes.some(([re]) => re.test("#/you")), "the You page has its route");

// 2. Your accounts: the work accounts the server offers, the privacy line, Skip until one is connected.
let html = dlg().innerHTML;
assert.match(html, /Connect your work\./);
assert.match(html, /data-act="connect" data-app="google-gmail"/);
assert.match(html, /Work Outlook/);
assert.doesNotMatch(html, /Outlook Calendar|data-app="slack"/, "a row for an account the server does not offer, or not mail and calendar");
assert.match(html, /Magnus reads your mail where it is kept\. It doesn&#39;t copy your mailbox, and nothing you connect trains a model\./);
assert.match(html, /data-onb-next>Skip for now/);
assert.doesNotMatch(html, /data-onb-back/, "the first screen has no way back");
connectors = connectors.map(c => c.name === "google-gmail" ? { ...c, state: "connected", account: "ann@work.example" } : c);
App.connectors = connectors;
listeners["magnus-render"]();
html = dlg().innerHTML;
assert.match(html, /<strong>ann@work\.example<\/strong><span class="small muted">Work Gmail/, "a connected account is labelled with its address");
assert.match(html, /class="primary" data-onb-next>Continue/);

// 3. Reach your Magnus: the phone row, and no channel row while the app has no Channels.
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /Reach Magnus anywhere\./);
assert.match(html, /Approve from your phone/);
assert.match(html, /https:\/\/m\.example\/#\/approve/);
assert.doesNotMatch(html, /data-reach-connect/, "a channel row was drawn with no Channels");
await click({ "data-reach-copy": "" });
same(copied, ["https://m.example/#/approve"]);
//    With Channels, each one the server offers, read from Channels.list; Connect calls it.
const linked = [];
const rowsNow = [{ id: "telegram", configured: true, available: true, linked: false }, { id: "slack", configured: true, available: false, linked: false }];
const TEXT = { telegram: { title: "Telegram", about: "Write to Magnus from Telegram.", privacy: "Telegram bot chats are not end-to-end encrypted.", connect: "Connect" },
  slack: { title: "Slack", about: "DM Magnus in Slack.", privacy: "", connect: "Link" } };
sandbox.Channels = {
  list: async () => rowsNow, text: id => TEXT[id], notAdded: "Ask your admin to add Magnus to Slack.",
  connect: async id => { linked.push(id); rowsNow[0].linked = true; rowsNow[0].account = "@ann"; return true; },
};
same([...(await Onboarding.channels()).map(c => c.name)], ["telegram", "slack"]);
await click({ "data-onb-back": "" });
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /data-reach-connect="telegram"[^>]*>Connect</);
assert.match(html, /Telegram bot chats are not end-to-end encrypted\./, "the channel's privacy line is shown");
assert.match(html, /data-channel="slack".*Ask your admin to add Magnus to Slack\./s, "Slack waiting for an admin says so");
assert.doesNotMatch(html, /data-reach-connect="slack"/, "a channel the admin has not added has no button");
await click({ "data-reach-connect": "telegram" });
same(linked, ["telegram"]);
html = dlg().innerHTML;
assert.match(html, /data-channel="telegram".*Connected as @ann/s, "a linked channel shows Connected and the account");
assert.match(html, /class="primary" data-onb-next>Continue/);
sandbox.Channels.list = async () => { throw Object.assign(new Error("no"), { status: 404 }); };
assert.equal((await Onboarding.channels()).length, 0, "a server without channels draws none");
sandbox.Channels.list = async () => [];

// 4. Your hours: filled from the device and the saved hours, saved with one tap.
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /<option value="Europe\/Berlin" selected>/, "the device's time zone is filled in");
assert.match(html, /value="08:30"/);
fields["[data-onb-tz]"] = { value: "Europe/Berlin" };
fields["[data-onb-start]"] = { value: "08:30" };
fields["[data-onb-end]"] = { value: "16:30" };
await click({ "data-onb-hours": "" });
same(calls.filter(c => c[0] === "prefs").at(-1), ["prefs", { timezone: "Europe/Berlin", working_hours: { start: "08:30", end: "16:30" } }]);

// 5. Your Magnus: ideas grouped, answered with the card's own buttons; a wait line when none.
html = dlg().innerHTML;
assert.match(html, /Let Magnus get to work\./);
assert.match(html, /Magnus is looking at your apps\. Its ideas will appear here and in Explore\./);
assert.match(html, /href="#\/routines"[^>]*>Browse routines/);
App.inbox = [
  { id: "s1", kind: "suggestion", status: "open", can_respond: true, created_at: "2", summary: "Inbox triage", details: { title: "Morning inbox triage", daily_at: "07:45" } },
  { id: "s2", kind: "suggestion", status: "open", can_respond: true, created_at: "1", summary: "Chase invoice", details: { title: "Chase the Acme invoice", plan: "Reply to Acme" } },
];
listeners["magnus-render"]();
html = dlg().innerHTML;
assert.ok(html.indexOf("Keep running") < html.indexOf("Morning inbox triage") && html.indexOf("Morning inbox triage") < html.indexOf("Hand off now") && html.indexOf("Hand off now") < html.indexOf("Chase the Acme invoice"), "ideas are not grouped Keep running, then Hand off now");
assert.match(html, /data-item="s1" data-decision="accept">Start/);
assert.match(html, /data-item="s2" data-decision="reject">Not now/);
assert.match(html, /data-onb-finish>Finish setup/);
await click({ "data-onb-find": "" });
same(calls.filter(c => c[0] === "chat").at(-1), ["chat", "Look at my last few weeks of mail and calendar and suggest three things you could take over for me, each with the evidence."]);
assert.equal(sandbox.location.hash, "#/chat/t-find");
//    Finish setup asks the server to open the welcome and lands in it.
answers["POST /v1/onboarding/start"] = { welcome_thread: "t-welcome", discovery: "running" };
await click({ "data-onb-finish": "" });
assert.ok(calls.some(c => c[0] === "POST" && c[1] === "/v1/onboarding/start"), "Finish setup did not ask for the welcome");
assert.equal(sandbox.location.hash, "#/chat/t-welcome");
assert.equal(dlg().open, false);
//    The thread may open a moment later, even with nothing connected to read: Finish waits for it.
answers["POST /v1/onboarding/start"] = { welcome_thread: null, discovery: "none" };
answers["GET /v1/onboarding"] = { welcome_thread: "t-late", discovery: "none" };
await click({ "data-onb-finish": "" });
assert.equal(sandbox.location.hash, "#/chat/t-late");
//    A server without the route and without a welcome: a new chat.
delete answers["POST /v1/onboarding/start"];
answers["GET /v1/onboarding"] = { welcome_thread: null, discovery: "none" };
await click({ "data-onb-finish": "" });
assert.equal(sandbox.location.hash, "#/chat/new");

// 6. The welcome conversation groups its offers; other conversations are left as they are.
const entries = [
  { id: "m", kind: "message", text: "Welcome" },
  { id: "a", kind: "suggestion_card", title: "Chase", group: "hand_off", schedule: "sch-9" },
  { id: "b", kind: "suggestion_card", title: "Brief", group: "keep_running", daily_at: "08:00" },
  { id: "c", kind: "suggestion_card", title: "Sync", group: "keep_running" },
  { id: "z", kind: "message", text: "I'm still reading your mail." },
];
answers["GET /v1/onboarding"] = { welcome_thread: "t-welcome", discovery: "running" };
await Welcome.refresh();
const welcome = Welcome.wrap({ load: async () => entries.slice() }, "t-welcome");
const shown = await welcome.load({});
same([...shown.map(e => e.id)], ["m", "b", "c", "a", "z"], "the card's group decides: keep_running first, then hand_off, whatever schedule says");
const heads = shown.map((e, i) => welcome.beforeItem(e, i, shown, {}));
same([...heads].map(h => (h.match(/>([^<]+)<\/h2>/) || [])[1] || ""), ["", "Keep running", "", "Hand off now", ""]);
const other = Welcome.wrap({ load: async () => entries.slice() }, "t-other");
same([...(await other.load({})).map(e => e.id)], entries.map(e => e.id), "an ordinary conversation was rearranged");
assert.equal(other.beforeItem(entries[1], 1, entries, {}), "");

// 7. The You page: Magnus noticed first, with quotes, Keep and Wrong; then the rest.
memory = [{ id: "f1", fact: "Prefers short updates", at: "old" }];
answers["GET /v1/memory/noticed"] = { noticed: [{ id: "n1", kind: "role", statement: "You handle supplier invoices", sources: [{ handle: "gmail:1", label: "Mail to Acme, 3 Nov", quote: "I'll pay the invoice Friday" }, { handle: "gmail:2", label: "Mail to Brio", quote: "Sending the PO now" }], at: "now" }] };
answers["POST /v1/memory/noticed/n1/keep"] = () => { answers["GET /v1/memory/noticed"] = { noticed: [] }; return { fact: { id: "f2", fact: "You handle supplier invoices", at: "now" } }; };
App.schedules = [{ id: "sc1", title: "Morning brief", daily_at: "08:00" }, { id: "sc2", title: "Old", ended: "done" }];
App.connectors = connectors;
const main = { innerHTML: "" };
await routes.find(([re]) => re.test("#/you"))[1](main);
html = main.innerHTML;
const order = ["Magnus noticed", "Your hours and time zone", "How to reach you", "Connected accounts", "What Magnus remembers", "Your routines"].map(t => html.indexOf(`<h2>${t}</h2>`));
assert.ok(order.every((n, i) => n >= 0 && (i === 0 || n > order[i - 1])), `the You page's sections, in order: ${order}`);
assert.match(html, /Magnus is still reading your mail and calendar\./);
assert.match(html, /You handle supplier invoices/);
assert.match(html, /<q>I&#39;ll pay the invoice Friday<\/q>/);
assert.match(html, /ann@work\.example/);
assert.match(html, /Morning brief/);
assert.doesNotMatch(html, />Old</, "an ended routine is listed");
assert.match(html, /href="#\/settings\/memory"/);
await main.onclick(target({ "data-noticed-act": "keep", "data-noticed": "n1" }));
assert.ok(calls.some(c => c[0] === "POST" && c[1] === "/v1/memory/noticed/n1/keep"));
html = main.innerHTML;
const remembered = html.slice(html.indexOf("<h2>What Magnus remembers</h2>"));
assert.match(remembered, /You handle supplier invoices/, "a kept fact moves into What Magnus remembers");
assert.doesNotMatch(html.slice(0, html.indexOf("<h2>Your hours")), /data-noticed="n1"/, "a kept proposal is still under Magnus noticed");
answers["GET /v1/memory/noticed"] = { noticed: [{ id: "n2", kind: "preference", statement: "No calls before 10", sources: [], at: "now" }] };
answers["POST /v1/memory/noticed/n2/wrong"] = {};
await main.onclick(target({ "data-noticed-act": "wrong", "data-noticed": "n2" }));
assert.ok(calls.some(c => c[0] === "POST" && c[1] === "/v1/memory/noticed/n2/wrong"));
await main.onclick(target({ "data-act": "mem-forget", "data-id": "f1" }));
same(calls.filter(c => c[0] === "forget"), [["forget", "f1"]]);
//    A server without the noticed list shows nothing for it.
delete answers["GET /v1/memory/noticed"];
answers["GET /v1/onboarding"] = { welcome_thread: null, discovery: "done" };
await routes.find(([re]) => re.test("#/you"))[1](main);
assert.match(main.innerHTML, /Nothing new\./);
assert.doesNotMatch(main.innerHTML, /still reading/);

console.log("onboarding check passed");
