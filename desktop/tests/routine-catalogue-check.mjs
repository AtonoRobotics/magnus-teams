// The routine catalogue page (desktop/ui/routine-catalogue.js, #/routines):
// what the person can run first, by category; what needs an app links to
// it in the Library; installing makes a schedule through the schedule API
// with the entry's instructions, inputs filled in; an on-demand one starts
// a chat with them instead. With a Slack report channel, a box has the
// routine post its report there.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = f => readFileSync(join(here, "../ui", f), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
// The schedule's own words, as the app says them (app-chat.js).
const chat = ui("app-chat.js");
const ruleSrc = chat.slice(chat.indexOf("function rule(e) {"), chat.indexOf("\n}\n", chat.indexOf("function rule(e) {")) + 3);

const mail = (gmail, outlook) => [{ id: "google-gmail", name: "Gmail", connected: gmail }, { id: "microsoft-outlook", name: "Outlook", connected: outlook }];
const CATALOGUE = [
  { id: "unanswered-sent-mail", title: "Follow up on unanswered mail", outcome: "Every email I sent gets a follow-up", category: "Inbox", requires: mail(true, true), available: true, when: "weekdays 10:00", inputs: [{ key: "days", label: "Working days without a reply", placeholder: "3", default: "3" }], per_account: true, instructions: "Mail with no reply for {days} working days. Every follow-up stays a draft for my approval; nothing is sent." },
  { id: "supplier-rfq", title: "Find suppliers and compare quotes", outcome: "A comparison of suppliers", category: "Purchasing", requires: [], available: true, when: "on-demand", inputs: [{ key: "product", label: "Product or part to source", placeholder: "50 hinges" }], per_account: false, instructions: "Supplier research for {product}. Every quote request stays a draft for my approval." },
  { id: "overdue-invoices", title: "Overdue invoice sweep", outcome: "Every overdue invoice has a reminder drafted", category: "Receivables", requires: mail(true, false), available: true, when: "weekdays 09:00", inputs: [{ key: "days", label: "Days past due", placeholder: "7", default: "7" }], per_account: false, instructions: "Invoices more than {days} days past due. Every reminder stays a draft for my approval; nothing is sent." },
  { id: "pr-review-queue", title: "Pull request review queue", outcome: "Pull requests waiting on you", category: "Office ops", requires: [{ id: "github", name: "GitHub", connected: false }], available: false, when: "weekdays 09:00", inputs: [], per_account: false, instructions: "The pull requests waiting for my review." },
];

const created = [];
let toasted = "";
const sandbox = {
  esc,
  enc: encodeURIComponent,
  paint: (el, html) => { el.innerHTML = html; },
  toast: m => { toasted = m; },
  refresh: async () => {},
  App: { seq: 1, schedules: [], appSearch: null, sendOnOpen: false },
  Server: {
    routines: { catalog: async () => ({ routines: CATALOGUE }) },
    schedules: { create: async b => { created.push(b); return { id: `sched-${created.length}` }; } },
  },
  location: { hash: "#/routines" },
};
sandbox.globalThis = sandbox;
vm.runInNewContext(`${ruleSrc}\n${ui("routine-catalogue.js")}\nglobalThis.RoutineCatalogue = RoutineCatalogue;`, sandbox);
const { RoutineCatalogue } = sandbox;

/** A click on the element matching `sel`, with `dataset`. */
const click = (main, sel, dataset = {}) => main.onclick({ target: { closest: s => (s === sel ? { dataset } : null) } });
const type = (main, dataset, value) => main.oninput({ target: { dataset, value } });
const newMain = () => ({ innerHTML: "", onclick: null, oninput: null, isConnected: true, querySelector: () => null });

// 1. When an entry runs, in the schedule's own words.
assert.equal(RoutineCatalogue.whenLabel("weekdays 08:00"), "Weekdays at 08:00");
assert.equal(RoutineCatalogue.whenLabel("monthly 25 09:00"), "Monthly on day 25 at 09:00");
assert.equal(RoutineCatalogue.whenLabel("on-demand"), "When you start it");

// 2. What the person can run comes first, by category; what needs an app says which and links to it.
const main = newMain();
await RoutineCatalogue.show(main);
const html = main.innerHTML;
assert.match(html, /<h1>Routines<\/h1>/);
assert.ok(html.indexOf("Ready to install") < html.indexOf("Connect an app to use"), "available entries come first");
assert.ok(html.indexOf(">Inbox<") < html.indexOf(">Purchasing<") && html.indexOf(">Purchasing<") < html.indexOf(">Receivables<"), "grouped in the categories' order");
assert.match(html, /Connect <a href="#\/library\/github">GitHub<\/a> to use this\./);
assert.doesNotMatch(html, /data-routine-open="pr-review-queue"/, "an entry that needs an app cannot be installed");
assert.match(html, /data-routine-open="overdue-invoices"/);
assert.match(html, /Weekdays at 09:00/);

// 3. Install: the inputs start filled where obvious, the time is confirmed, and a schedule is made with the instructions as its task.
await click(main, "[data-routine-open]", { routineOpen: "overdue-invoices" });
assert.match(main.innerHTML, /data-routine-input="overdue-invoices:days"[^>]*value="7"/);
assert.match(main.innerHTML, /type="time" data-routine-time="overdue-invoices" value="09:00"/);
assert.match(main.innerHTML, /Invoices more than 7 days past due/, "what Magnus will do, with the inputs filled in");
assert.doesNotMatch(main.innerHTML, /data-routine-report/, "a report channel is offered where there is none");
type(main, { routineInput: "overdue-invoices:days" }, "14");
type(main, { routineTime: "overdue-invoices" }, "07:15");
await click(main, "[data-routine-install]", { routineInstall: "overdue-invoices" });
assert.deepEqual(JSON.parse(JSON.stringify(created)), [{ title: "Overdue invoice sweep", text: "Invoices more than 14 days past due. Every reminder stays a draft for my approval; nothing is sent.", daily_at: "weekdays 07:15" }]);
assert.equal(toasted, 'Installed "Overdue invoice sweep": Weekdays at 07:15.');
assert.doesNotMatch(main.innerHTML, /data-install-for/, "the install closes once made");

// 4. A routine that runs per account is installed once for each connected account.
created.length = 0;
await click(main, "[data-routine-open]", { routineOpen: "unanswered-sent-mail" });
assert.match(main.innerHTML, /once for each of your accounts: Gmail and Outlook/);
await click(main, "[data-routine-install]", { routineInstall: "unanswered-sent-mail" });
assert.deepEqual(created.map(b => [b.title, b.daily_at]), [["Follow up on unanswered mail · Gmail", "weekdays 10:00"], ["Follow up on unanswered mail · Outlook", "weekdays 10:00"]]);
assert.match(created[1].text, /no reply for 3 working days\. .* Work in my Outlook account\.$/);

// 5. An input with nothing in it stops the install and says which.
created.length = 0;
await click(main, "[data-routine-open]", { routineOpen: "supplier-rfq" });
assert.match(main.innerHTML, />Start now</, "an on-demand entry starts, it is not scheduled");
assert.doesNotMatch(main.innerHTML, /data-routine-time="supplier-rfq"/, "an on-demand entry asks no time");
await click(main, "[data-routine-install]", { routineInstall: "supplier-rfq" });
assert.match(main.innerHTML, /role="alert">Fill in &#34;Product or part to source&#34; first\./);
assert.equal(created.length, 0);

// 6. An on-demand entry starts a chat with its instructions.
type(main, { routineInput: "supplier-rfq:product" }, "brass hinges");
await click(main, "[data-routine-install]", { routineInstall: "supplier-rfq" });
assert.equal(created.length, 0, "no schedule for an on-demand entry");
assert.equal(sandbox.App.appSearch, "Supplier research for brass hinges. Every quote request stays a draft for my approval.");
assert.equal(sandbox.App.sendOnOpen, true);
assert.equal(sandbox.location.hash, "#/chat/new");

// 7. #/routines/<id> opens that entry's install; one already installed says so.
sandbox.App.schedules = [{ id: "s1", title: "Overdue invoice sweep" }];
const focused = newMain();
await RoutineCatalogue.show(focused, "overdue-invoices");
assert.match(focused.innerHTML, /data-install-for="overdue-invoices"/);
await click(focused, "[data-routine-cancel]");
assert.match(focused.innerHTML, /Installed · manage/);

// 8. Explore's few: the ones the person can install now, each opening its install.
assert.match(RoutineCatalogue.teaserHtml(2), /href="#\/routines\/unanswered-sent-mail"[\s\S]*href="#\/routines\/supplier-rfq"/);
assert.doesNotMatch(RoutineCatalogue.teaserHtml(2), /overdue-invoices/);
assert.doesNotMatch(RoutineCatalogue.teaserHtml(4), /pr-review-queue/);

// 9. With a Slack report channel, a ticked box has the routine post its report there.
sandbox.App.schedules = [];
sandbox.Server.reach = { list: async () => ({ channels: [{ id: "telegram", configured: true, available: true, linked: true }, { id: "slack", configured: true, available: true, linked: true, report: "#reports" }] }) };
const reporting = newMain();
await RoutineCatalogue.show(reporting, "overdue-invoices");
assert.match(reporting.innerHTML, /<label class="routine-check"><input type="checkbox" data-routine-report="overdue-invoices"> Post the report to #reports<\/label>/);
const sentence = RoutineCatalogue.REPORT_SENTENCE;
assert.ok(!reporting.innerHTML.includes(esc(sentence)), "the report goes to the channel before the box is ticked");
reporting.onchange({ target: { dataset: { routineReport: "overdue-invoices" }, checked: true } });
assert.match(reporting.innerHTML, /data-routine-report="overdue-invoices" checked>/);
assert.ok(reporting.innerHTML.includes(esc(sentence)), "what Magnus will do names the post");
created.length = 0;
await click(reporting, "[data-routine-install]", { routineInstall: "overdue-invoices" });
assert.ok(created[0].text.endsWith(`nothing is sent. ${sentence}`), created[0].text);
// The sentence names the tool the server offers, in the server's words.
const report = readFileSync(join(here, "../../crates/magnus/src/channels/slack/report.rs"), "utf8");
assert.equal(/ROUTINE_SENTENCE: &str = "([^"]+)";/.exec(report)?.[1], sentence);
assert.ok(sentence.includes(/pub const TOOL: &str = "([^"]+)";/.exec(report)?.[1] || "?"));

// 10. The page is served, loaded before Explore, and styled in its own sheet.
const index = ui("index.html");
assert.ok(index.indexOf('<script src="routine-catalogue.js">') < index.indexOf('<script src="discover.js">'));
assert.match(index, /<link rel="stylesheet" href="routines\.css">/);
const assets = readFileSync(join(here, "../../crates/magnus/src/ui/assets.rs"), "utf8");
assert.ok(assets.includes('("routine-catalogue.js", "text/javascript') && assets.includes('("routines.css", "text/css'));
assert.match(chat, /route\(\/\^#\\\/routines/);

console.log("routine catalogue check passed");
