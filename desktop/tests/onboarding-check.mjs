// The onboarding flow (onboarding.js) and its context screens
// (onboarding-context.js), the welcome conversation's groups (welcome.js)
// and the You page (you.js), run against a small fake page
// (decisions/2026-11-28-onboarding-in-magnus.md,
// 2026-11-29-onboarding-gathers-context.md).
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
    onboarding: {
      state: () => call("GET", "/v1/onboarding"),
      start: () => call("POST", "/v1/onboarding/start"),
      about: () => call("GET", "/v1/onboarding/about"),
      setAbout: b => call("PUT", "/v1/onboarding/about", b),
      company: () => call("GET", "/v1/onboarding/company"),
      setCompany: b => call("PUT", "/v1/onboarding/company", b),
      noticed: () => call("GET", "/v1/memory/noticed"),
      keep: (id, b = {}) => call("POST", `/v1/memory/noticed/${id}/keep`, b),
      wrong: id => call("POST", `/v1/memory/noticed/${id}/wrong`, {}),
    },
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
for (const f of ["explore-ideas.js", "onboarding-context.js", "onboarding.js", "welcome.js", "you.js"]) vm.runInContext(ui(f), sandbox, { filename: f });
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
assert.doesNotMatch(html, /Outlook Calendar|data-app="asana"/, "a row for an account the server does not offer");
assert.match(html, /Your work apps<\/h2><ul class="onb-list"><li class="onb-row" data-account="slack">/, "the work apps the server offers follow mail and calendar");
assert.match(html, /Magnus reads your mail where it is kept\. It doesn&#39;t copy your mailbox, and nothing you connect trains a model\./);
assert.match(html, /data-onb-next>Skip for now/);
assert.doesNotMatch(html, /data-onb-back/, "the first screen has no way back");
connectors = connectors.map(c => c.name === "google-gmail" ? { ...c, state: "connected", account: "ann@work.example" } : c);
App.connectors = connectors;
listeners["magnus-render"]();
html = dlg().innerHTML;
assert.match(html, /<strong>ann@work\.example<\/strong><span class="small muted">Work Gmail/, "a connected account is labelled with its address");
assert.match(html, /class="primary" data-onb-next>Continue/);
assert.match(html, /Step 1 of 5/, "a member sees five screens: no Your company");

// 2b. About you: nothing noticed yet, so every field; only what was typed is saved, as the person's words.
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /About you\./);
assert.match(html, /Only you see these, and Magnus when it works for you\./);
for (const f of ["role", "looks_after", "priority-0", "priority-1", "priority-2", "deals_with", "work_with"]) assert.match(html, new RegExp(`data-ctx-field="${f}"`), `About you has no ${f}`);
assert.match(html, /placeholder="Head of purchasing at Acme"/);
assert.match(html, /data-onb-next>Skip for now/);
assert.doesNotMatch(html, /Magnus is reading your mail/, "the reading line while nothing reads");
assert.doesNotMatch(html, /Your company\./, "a member was shown Your company");
fields['[data-ctx-field="role"]'] = { value: "Head of purchasing at Acme" };
fields['[data-ctx-field="priority-0"]'] = { value: "Close the Q1 supplier contracts" };
fields['[data-ctx-field="work_with"]'] = { value: " Short replies. " };
answers["PUT /v1/onboarding/about"] = b => ({ role: b.role, looks_after: "", priorities: b.priorities, deals_with: "", work_with: b.work_with });
await click({ "data-ctx-save": "" });
same(calls.filter(c => c[0] === "PUT" && c[1] === "/v1/onboarding/about").at(-1), ["PUT", "/v1/onboarding/about", { role: "Head of purchasing at Acme", work_with: "Short replies.", priorities: ["Close the Q1 supplier contracts"] }]);
//    Saved again unchanged, nothing is sent; Back shows what is saved.
await click({ "data-onb-back": "" });
assert.match(dlg().innerHTML, /value="Head of purchasing at Acme"/);
const aboutPuts = calls.filter(c => c[1] === "/v1/onboarding/about" && c[0] === "PUT").length;
await click({ "data-ctx-save": "" });
assert.equal(calls.filter(c => c[1] === "/v1/onboarding/about" && c[0] === "PUT").length, aboutPuts, "an unchanged About you was sent again");
for (const k of Object.keys(fields)) delete fields[k];

// 3. Reach your Magnus (the unchanged Save above moved on): the phone row, and no channel row while the app has no Channels.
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

// 4. How you work: filled from the device and the saved hours, with how meetings are booked, saved in one preference.
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /How you work\./);
assert.doesNotMatch(html, /Your hours/, "the old screen's name");
assert.match(html, /Only you see these; Magnus follows them when it books or proposes meetings\./);
assert.match(html, /<option value="Europe\/Berlin" selected>/, "the device's time zone is filled in");
assert.match(html, /value="08:30"/);
for (const f of ["meetings", "lunch_rule", "focus_rule", "nmd_rule", "nmd_day", "buffer", "cap", "video"]) assert.match(html, new RegExp(`data-ctx-field="${f}"`), `How you work has no ${f}`);
assert.match(html, /<option value="google_meet">Google Meet<\/option>/);
assert.match(html, /data-onb-next>Skip for now/);
const set = (f, v) => { fields[`[data-ctx-field="${f}"]`] = { value: v }; };
[["timezone", "Europe/Berlin"], ["start", "08:30"], ["end", "16:30"], ["meetings", "consolidate"], ["lunch_rule", "avoid"], ["lunch_start", "12:00"], ["lunch_end", "13:00"], ["buffer", "10"], ["cap", "5"], ["video", "zoom"]].forEach(([f, v]) => set(f, v));
await click({ "data-ctx-save": "" });
same(calls.filter(c => c[0] === "prefs").at(-1), ["prefs", { timezone: "Europe/Berlin", working_hours: { start: "08:30", end: "16:30" },
  scheduling: { meetings: "consolidate", lunch: { rule: "avoid", start: "12:00", end: "13:00" }, focus: null, no_meeting_day: null, buffer_minutes: 10, max_meetings_per_day: 5, video: "zoom" } }]);
for (const k of Object.keys(fields)) delete fields[k];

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
answers["GET /v1/onboarding/about"] = { role: "Head of purchasing at Acme", looks_after: "", priorities: ["Close the Q1 supplier contracts"], deals_with: "", work_with: "Short replies." };
App.prefs = { ...App.prefs, scheduling: { meetings: "consolidate", lunch: { rule: "avoid", start: "12:00", end: "13:00" }, focus: null, no_meeting_day: { rule: "never", day: "wednesday" }, buffer_minutes: 10, max_meetings_per_day: null, video: "zoom" } };
App.schedules = [{ id: "sc1", title: "Morning brief", daily_at: "08:00" }, { id: "sc2", title: "Old", ended: "done" }];
App.connectors = connectors;
const main = { innerHTML: "" };
await routes.find(([re]) => re.test("#/you"))[1](main);
html = main.innerHTML;
const order = ["Magnus noticed", "About you", "How you work", "How to reach you", "Connected accounts", "What Magnus remembers", "Your routines"].map(t => html.indexOf(`<h2>${t}</h2>`));
assert.ok(order.every((n, i) => n >= 0 && (i === 0 || n > order[i - 1])), `the You page's sections, in order: ${order}`);
assert.match(html, /Magnus is still reading your connected apps\./);
assert.match(html, /<dt>Role<\/dt><dd>Head of purchasing at Acme<\/dd>/, "About you does not show the role");
assert.match(html, /<dt>Priorities now<\/dt><dd>Close the Q1 supplier contracts<\/dd>/);
assert.match(html, /<dt>How Magnus works with you<\/dt><dd>Short replies\.<\/dd>/);
assert.match(html, /Meetings consolidated onto busier days · Lunch 12:00–13:00 \(avoid meetings\) · No meetings on Wednesday \(never book\) · 10 min between meetings · Zoom/, "How you work does not sum up the scheduling");
assert.doesNotMatch(html, /Your hours and time zone/);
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

// 8. Evidence first, for an admin while Magnus reads: proposals arrive on the
//    context screens with Keep, Edit and Wrong; Your company only for an admin
//    whose company context is empty; the fields below are for what was not found.
const tick = () => new Promise(r => setTimeout(r, 5));
const last = (method, path) => calls.filter(c => c[0] === method && c[1] === path).at(-1);
for (const k of Object.keys(fields)) delete fields[k];
const src = [{ handle: "m1", label: "Mail: PO 114", quote: "Head of Purchasing, Acme GmbH" }];
const role = { id: "r1", kind: "role", statement: "You are head of purchasing at Acme", sources: src, at: "now" };
const prio = { id: "p1", kind: "priority", statement: "Renewing the freight contract before March", sources: src, at: "now" };
const contact = { id: "k1", kind: "contact", statement: "You deal most with Brio Freight", sources: src, at: "now" };
const company = { id: "c1", kind: "company_name", statement: "Acme GmbH", sources: src, at: "now" };
const schedule = { id: "s1", kind: "schedule", statement: "08:00–16:00 Europe/London, no meetings before 09:00", sources: src, at: "now",
  prefs: { timezone: "Europe/London", working_hours: { start: "08:00", end: "16:00" }, scheduling: { meetings: "consolidate", lunch: null, focus: { rule: "never", start: "08:00", end: "09:00" }, no_meeting_day: null, buffer_minutes: null, max_meetings_per_day: null, video: "microsoft_teams" } } };
const emptyAbout = { role: "", looks_after: "", priorities: [], deals_with: "", work_with: "" };
const emptyCompany = { name: "", does: "", website: "", customers: "", suppliers: "", who: "", projects: "", sales: "" };
answers["GET /v1/onboarding"] = { welcome_thread: "t-welcome", discovery: "running", company_due: true };
answers["GET /v1/onboarding/about"] = emptyAbout;
answers["GET /v1/onboarding/company"] = emptyCompany;
answers["GET /v1/memory/noticed"] = { noticed: [role, contact, company, schedule] };
answers["POST /v1/memory/noticed/r1/keep"] = () => { answers["GET /v1/onboarding/about"] = { ...emptyAbout, role: role.statement }; return { fact: { id: "f9", fact: role.statement } }; };
answers["POST /v1/memory/noticed/k1/wrong"] = {};
answers["PUT /v1/onboarding/about"] = b => ({ ...emptyAbout, role: role.statement, ...b });
answers["PUT /v1/onboarding/company"] = b => ({ ...emptyCompany, name: "Acme GmbH", ...b, kept: undefined });
answers["POST /v1/memory/noticed/s1/keep"] = b => ({ prefs: { ...App.prefs, ...b.prefs } });
await Onboarding.open();
assert.match(dlg().innerHTML, /Step 1 of 6/, "an admin with no company context sees six screens");
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /About you\./);
assert.match(html, /Magnus is reading your connected apps\. What it finds appears here\./);
assert.match(html, /Magnus noticed from your apps/);
assert.match(html, /data-noticed="r1".*You are head of purchasing at Acme.*<q>Head of Purchasing, Acme GmbH<\/q>.*data-noticed-act="keep">Keep.*data-noticed-act="edit">Edit.*data-noticed-act="wrong">Wrong/s);
assert.doesNotMatch(html, /data-ctx-field="role"/, "the role field beside a role Magnus found");
assert.doesNotMatch(html, /data-ctx-field="deals_with"/);
assert.match(html, /data-ctx-field="looks_after"/, "a field nothing was found for is hidden");
assert.doesNotMatch(html, /Acme GmbH<\/strong>|Magnus noticed from your calendar/, "another screen's proposal on About you");
//    A proposal that arrives while the person is on the screen appears there.
answers["GET /v1/memory/noticed"] = { noticed: [role, prio, contact, company, schedule] };
await tick();
html = dlg().innerHTML;
assert.match(html, /data-noticed="p1"/, "a proposal that arrived later is not shown");
//    Keep writes the fact; Wrong says so; Edit puts the words in the field, and Save keeps them as the person's.
await click({ "data-noticed-act": "keep", "data-noticed": "r1" });
same(last("POST", "/v1/memory/noticed/r1/keep"), ["POST", "/v1/memory/noticed/r1/keep", {}]);
await click({ "data-noticed-act": "wrong", "data-noticed": "k1" });
same(last("POST", "/v1/memory/noticed/k1/wrong"), ["POST", "/v1/memory/noticed/k1/wrong", {}]);
await click({ "data-noticed-act": "edit", "data-noticed": "p1" });
html = dlg().innerHTML;
assert.match(html, /data-ctx-field="role" placeholder="[^"]*" value="You are head of purchasing at Acme"/, "a kept role is not in its field");
assert.match(html, /data-ctx-field="priority-0" aria-label="Priority 1" value="Renewing the freight contract before March"/, "Edit did not fill the priority");
assert.doesNotMatch(html, /data-noticed="p1"|data-noticed="k1"|data-noticed="r1"/, "an answered or edited proposal is still listed");
fields['[data-ctx-field="priority-0"]'] = { value: "Renewing the freight contract before April" };
await click({ "data-ctx-save": "" });
same(last("PUT", "/v1/onboarding/about"), ["PUT", "/v1/onboarding/about", { priorities: ["Renewing the freight contract before April"], kept: ["p1"] }]);
// Your company: its proposal, its fields, Keep into the company document, and Save.
html = dlg().innerHTML;
assert.match(html, /Your company\./);
assert.match(html, /Everyone in the company sees this, and Magnus uses it for all of them\./);
assert.match(html, /data-noticed="c1".*Acme GmbH/s);
assert.doesNotMatch(html, /data-ctx-field="name"/);
for (const f of ["does", "website", "customers", "suppliers", "who", "projects", "sales"]) assert.match(html, new RegExp(`data-ctx-field="${f}"`), `Your company has no ${f}`);
assert.match(html, /placeholder="Ana: invoices and payments; Lee: purchasing"/);
assert.match(html, /data-onb-next>Skip for now/);
await click({ "data-noticed-act": "keep", "data-noticed": "c1" });
same(last("PUT", "/v1/onboarding/company"), ["PUT", "/v1/onboarding/company", { name: "Acme GmbH", kept: ["c1"] }]);
assert.ok(!calls.some(c => c[1] === "/v1/memory/noticed/c1/keep"), "a company proposal was kept as a memory");
fields['[data-ctx-field="does"]'] = { value: "Industrial valves for water utilities" };
await click({ "data-ctx-save": "" });
same(last("PUT", "/v1/onboarding/company"), ["PUT", "/v1/onboarding/company", { does: "Industrial valves for water utilities" }]);
// Reach, then How you work: the schedule Magnus noticed, its form hidden until Edit, and Save keeps it edited.
assert.match(dlg().innerHTML, /Reach Magnus anywhere\./);
await click({ "data-onb-next": "" });
html = dlg().innerHTML;
assert.match(html, /Magnus noticed from your calendar: 08:00–16:00 Europe\/London, no meetings before 09:00/);
assert.doesNotMatch(html, /data-ctx-field="timezone"/, "the form beside the schedule Magnus found");
await click({ "data-noticed-act": "edit", "data-noticed": "s1" });
html = dlg().innerHTML;
assert.match(html, /<option value="Europe\/London" selected>/, "Edit did not fill the time zone");
assert.match(html, /data-ctx-field="start" value="08:00"/);
assert.match(html, /data-ctx-field="focus_rule"[^>]*><option value="">No rule<\/option><option value="prefer">Prefer free<\/option><option value="avoid">Avoid meetings<\/option><option value="never" selected>/);
fields['[data-ctx-field="end"]'] = { value: "16:30" };
const prefsSets = calls.filter(c => c[0] === "prefs").length;
await click({ "data-ctx-save": "" });
same(last("POST", "/v1/memory/noticed/s1/keep"), ["POST", "/v1/memory/noticed/s1/keep", { prefs: { timezone: "Europe/London", working_hours: { start: "08:00", end: "16:30" },
  scheduling: { meetings: "consolidate", lunch: null, focus: { rule: "never", start: "08:00", end: "09:00" }, no_meeting_day: null, buffer_minutes: null, max_meetings_per_day: null, video: "microsoft_teams" } } }]);
assert.equal(calls.filter(c => c[0] === "prefs").length, prefsSets, "an edited schedule was saved beside its proposal");
assert.match(dlg().innerHTML, /Let Magnus get to work\./);
//    Reading ends: the line goes, and the screens stop asking.
answers["GET /v1/onboarding"] = { welcome_thread: "t-welcome", discovery: "done", company_due: false };
await click({ "data-onb-back": "" });
await tick();
await tick();
assert.doesNotMatch(dlg().innerHTML, /Magnus is reading your connected apps/);
const asked = calls.filter(c => c[1] === "/v1/memory/noticed" && c[0] === "GET").length;
await tick();
assert.equal(calls.filter(c => c[1] === "/v1/memory/noticed" && c[0] === "GET").length, asked, "the screens still ask once Magnus has read");
dlg().close();
//    An admin whose company context exists, and a member, see no Your company.
answers["GET /v1/onboarding"] = { welcome_thread: "t-welcome", discovery: "done", company_due: false };
await Onboarding.open();
assert.match(dlg().innerHTML, /Step 1 of 5/);
dlg().close();

// 9. On the You page, Keep answers a schedule into the preferences and a company proposal into the company document.
answers["GET /v1/memory/noticed"] = { noticed: [{ ...schedule, id: "s2" }, { ...company, id: "c2", kind: "company_website", statement: "acme.example" }] };
answers["POST /v1/memory/noticed/s2/keep"] = b => ({ prefs: { ...App.prefs, ...b.prefs } });
await routes.find(([re]) => re.test("#/you"))[1](main);
assert.match(main.innerHTML, /Magnus noticed from your calendar: 08:00–16:00/);
await main.onclick(target({ "data-noticed-act": "keep", "data-noticed": "s2" }));
same(last("POST", "/v1/memory/noticed/s2/keep"), ["POST", "/v1/memory/noticed/s2/keep", { prefs: schedule.prefs }]);
await main.onclick(target({ "data-noticed-act": "keep", "data-noticed": "c2" }));
same(last("PUT", "/v1/onboarding/company"), ["PUT", "/v1/onboarding/company", { website: "acme.example", kept: ["c2"] }]);
assert.equal(App.noticedCount, 0, "keeping all noticed items clears App.noticedCount");

// 10. Suite grouping & post-onboarding Admin › Company editor reuse.
connectors = [app("google-gmail", "Gmail"), app("google-calendar", "Google Calendar"), app("microsoft-outlook", "Outlook")];
App.connectors = connectors;
await Onboarding.open();
assert.match(dlg().innerHTML, /data-act="connect-suite"[^>]*data-suite="google"[^>]*data-apps="google-gmail,google-calendar"/, "two offered Google apps show 1-click Google Workspace suite connect");
assert.doesNotMatch(dlg().innerHTML, /data-suite="microsoft"/, "one Microsoft app alone does not show a suite row");
dlg().close();

for (const k of Object.keys(fields)) delete fields[k];
const adminBox = { innerHTML: "", isConnected: false, onclick: null };
answers["GET /v1/onboarding/company"] = { ...emptyCompany, name: "Acme GmbH", sales: "280k/mo", sales_visibility: "admins" };
answers["GET /v1/memory/noticed"] = { noticed: [] };
await vm.runInContext("OnbContext", sandbox).mountCompany(adminBox);
assert.match(adminBox.innerHTML, /<h2>Company<\/h2>.*data-ctx-field="sales_visibility"/s, "Admin › Company mounts shared form and sales_visibility selector");
fields['[data-ctx-field="sales_visibility"]'] = { value: "everyone" };
await adminBox.onclick(target({ "data-ctx-save": "" }));
same(last("PUT", "/v1/onboarding/company"), ["PUT", "/v1/onboarding/company", { sales_visibility: "everyone" }]);

console.log("onboarding check passed");
