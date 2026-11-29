// A shared project's apps can be granted and signed in from the app
// (the spec's grant of a shared connector with rules per role;
// 2026-11-28-projects-without-hoops, 4). The server half was
// there, but the app's Apps card went with the retired shared agent, so granting an
// app or signing the project in could be done only through the API. Now
// Project Settings has the card: the project's owner picks who each app is
// open to and connects or disconnects the project's own sign-in; everyone
// else sees what is open to them and changes nothing. There is no admin
// (the owner, 2026-11-29).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = f => readFileSync(join(here, "../ui", f), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const calls = [];
let confirm = true;
const apps = [
  { name: "crm", title: "CRM", roles: ["member", "owner"], signs_in: true, signed_in: false },
  { name: "mail", title: "Shared Mail", roles: ["member", "owner"], signs_in: true, signed_in: true },
  { name: "books", title: "Books", roles: ["owner"], signs_in: false, signed_in: false },
  { name: "forge", title: "Forge", roles: [], signs_in: true, signed_in: false },
];
const home = {
  id: "w", name: "Alpha", role: "owner", me: "dana", me_name: "Dana", agent: { id: "agent:me", name: "My Magnus", mention: "Magnus" },
  members: [{ id: "dana", name: "Dana", role: "owner", online: true }, { id: "leo", name: "Leo", role: "member", online: false }],
  channels: [], projects: [], apps,
};
const sandbox = {
  UI: {}, route: () => {}, esc, enc: encodeURIComponent, $$: () => [], paint: () => true, when: () => "", firstLine: s => String(s || ""),
  $: () => null, icon: k => `<svg data-icon="${k}"></svg>`, toast: () => {}, ask: async () => confirm,
  Compose: { markdown: s => esc(s), maskedText: s => esc(s) },
  api: async (m, p, b) => {
    // Cloned out of the sandbox, whose objects are of another realm.
    calls.push(JSON.parse(JSON.stringify([m, p, b ?? null])));
    if (p.endsWith("/sign-in")) return { authorize_url: "https://crm.example/authorize", state: "s1" };
    return { ok: true };
  },
  localStorage: { getItem: () => null, setItem: () => {} },
  document: { addEventListener: () => {}, hidden: false, hasFocus: () => false, body: { append() {} } },
  location: { hash: "#/shared/w", origin: "https://server", pathname: "/" }, setTimeout: () => 0, clearTimeout: () => {}, console,
};
sandbox.globalThis = sandbox;
const files = ["server.js", "shared.js", "shared-people.js", "shared-apps.js"].map(ui);
const opened = [];
vm.runInNewContext(`${files.join("\n")}
globalThis.Magnus = { kind: "desktop", api: (m, p, b) => api(m, p, b),
  loopbackOpen: async () => "http://127.0.0.1:9/cb", openExternal: async u => { __opened.push(u); }, loopbackWait: async () => ({ state: "s1", code: "c1" }) };`, Object.assign(sandbox, { __opened: opened }));

const member = { ...home, role: "member", me: "leo" };

// The owner sees every app, picks who each is open to, and connects or
// disconnects the project's sign-in to the open ones.
const mine = sandbox.sharedAppsHtml(home);
for (const a of apps) assert.match(mine, new RegExp(`data-app="${a.name}"`), `the owner does not see ${a.title}`);
assert.equal((mine.match(/data-app-roles/g) || []).length, 4, "the owner cannot choose who each app is open to");
assert.match(mine.split('data-app="crm"')[1].split("data-app=")[0], /data-app-connect/, "an open app with no sign-in offers no Connect");
assert.match(mine.split('data-app="mail"')[1].split("data-app=")[0], /Connected[^]*data-app-disconnect/, "a signed-in app offers no Disconnect");
assert.doesNotMatch(mine.split('data-app="forge"')[1], /data-app-connect|data-app-disconnect/, "an app open to no one offers a sign-in");
assert.match(mine.split('data-app="books"')[1], /<option value="owner" selected>Only me/, "an app open to the owner alone is not shown so");
assert.doesNotMatch(mine, /admin/i, "the card still offers an admin choice");

// Everyone else sees only what is open to them, and no control.
const theirs = sandbox.sharedAppsHtml(member);
assert.match(theirs, /CRM[^]*Everyone but guests/);
assert.match(theirs, /Shared Mail[^]*Connected/);
assert.doesNotMatch(theirs, /Forge|Books|data-app-roles|data-app-connect|data-app-disconnect/, "a member is shown an app not open to them, or offered to change the project's apps");
assert.equal(sandbox.sharedAppsHtml({ ...member, apps: [apps[2]] }), "", "a card with nothing open is drawn");

// The card sits between the roster and the Danger Zone.
const page = sandbox.sharedPeopleHtml(home, [], [], sandbox.sharedAppsHtml(home));
assert.ok(page.indexOf("data-peer-roster") < page.indexOf("data-shared-apps") && page.indexOf("data-shared-apps") < page.indexOf("people-danger"), "the Apps card is out of place");

// The wiring calls the project's routes, once per redraw-proof root.
const handlers = {};
const root = { dataset: {}, addEventListener: (k, f) => { (handlers[k] ||= []).push(f); } };
let reloads = 0;
sandbox.wireSharedApps(root, "w", home, async () => { reloads++; });
sandbox.wireSharedApps(root, "w", home, async () => { reloads++; });
assert.equal(handlers.click.length, 1, "the card's handlers were bound twice");
const row = name => ({ dataset: { app: name } });
const target = (name, attr, value) => ({ value, matches: s => s === attr, closest: s => s === "[data-app]" ? row(name) : s === attr ? {} : null });

await handlers.change[0]({ target: target("forge", "[data-app-roles]", "members") });
assert.deepEqual(calls.at(-1), ["POST", "/v1/workspaces/w/connectors", { app: "forge", roles: ["member", "owner"] }]);
await handlers.change[0]({ target: target("crm", "[data-app-roles]", "off") });
assert.deepEqual(calls.at(-1), ["POST", "/v1/workspaces/w/connectors", { app: "crm", roles: [] }], "taking an app away sends roles");

calls.length = 0;
await handlers.click[0]({ target: target("crm", "[data-app-connect]") });
assert.deepEqual(calls.map(c => [c[0], c[1]]), [["POST", "/v1/workspaces/w/connectors/crm/sign-in"], ["POST", "/v1/workspaces/w/connectors/crm/sign-in/complete"]]);
assert.deepEqual(calls[0][2], { redirect_uri: "http://127.0.0.1:9/cb" });
assert.deepEqual(calls[1][2], { state: "s1", code: "c1" });
assert.deepEqual(opened, ["https://crm.example/authorize"]);

calls.length = 0; confirm = false;
await handlers.click[0]({ target: target("mail", "[data-app-disconnect]") });
assert.equal(calls.length, 0, "disconnecting asked nothing first");
confirm = true;
await handlers.click[0]({ target: target("mail", "[data-app-disconnect]") });
assert.deepEqual(calls.map(c => [c[0], c[1]]), [["DELETE", "/v1/workspaces/w/connectors/mail/connection"]]);
assert.equal(reloads, 4, "the card was not redrawn after each change");

// Project Settings draws and wires it, and the page loads it.
const canvas = ui("shared-canvas.js");
assert.match(canvas, /sharedPeopleHtml\(home, candidates, caps, sharedAppsHtml\(home\)\)/);
assert.match(canvas, /wireSharedApps\(el, ws, home, again\)/);
const index = ui("index.html");
assert.ok(index.indexOf('src="shared-apps.js"') > index.indexOf('src="shared-people.js"') && index.indexOf('src="shared-apps.js"') < index.indexOf('src="shared-canvas.js"'), "index.html does not load shared-apps.js before the canvas");

console.log("shared-apps-check: ok");
