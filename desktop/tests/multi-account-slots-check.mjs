// Phase 3 regression check: multi-account connector slots in Library,
// per-slot disconnect, askAccountSlot normalization, StagedItem account badge,
// and routine allowed_accounts form/view wiring.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../ui");
const read = f => fs.readFileSync(path.join(uiDir, f), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

// 1. normalizeAccountSlot validates slot names cleanly.
{
  const connectSrc = read("connect.js");
  const normFn = connectSrc.match(/function normalizeAccountSlot\(typed\) \{[\s\S]*?\n\}/)?.[0];
  assert.ok(normFn, "normalizeAccountSlot exists in connect.js");
  const ctx = vm.createContext({});
  vm.runInContext(`${normFn}\nthis.normalizeAccountSlot = normalizeAccountSlot;`, ctx);
  assert.equal(ctx.normalizeAccountSlot("Work"), "work");
  assert.equal(ctx.normalizeAccountSlot("eu-store.myshopify.com"), "eu-store.myshopify.com");
  assert.equal(ctx.normalizeAccountSlot("primary"), null);
  assert.equal(ctx.normalizeAccountSlot("bad__slot"), null);
  assert.equal(ctx.normalizeAccountSlot("bad:slot"), null);
}

// 2. connectorBody renders multi-account slots, per-slot Disconnect, and + Add another account.
{
  const libSrc = read("app-library.js");
  assert.match(libSrc, /data-connected-accounts/, "connectorBody renders Connected accounts list when >1 slot connected");
  assert.match(libSrc, /data-act="connect-slot"/, "connectorBody offers + Add another account / + Connect another store");
  assert.match(libSrc, /Server\.connectors\.disconnect\(a\.dataset\.app,\s*slot\)/, "bindConnectorActs passes slot to Server.connectors.disconnect");

  const serverSrc = read("server.js");
  assert.match(serverSrc, /\/connection\$\{slot \? `\?slot=\$\{enc\(slot\)\}` : ""\}/, "Server.connectors.disconnect encodes ?slot= query");
}

// 3. stagedDraftCard displays originating account provenance and tasks-schedules.js renders allowed_accounts.
{
  const inboxSrc = read("app-inbox.js");
  const stagedFn = inboxSrc.match(/function stagedDraftCard\(st\) \{[\s\S]*?\n\}/)?.[0];
  const planLineFn = inboxSrc.match(/function planLine\(st\) \{[\s\S]*?\n\}/)?.[0];
  const ctx = vm.createContext({ esc, when: () => "1m ago" });
  vm.runInContext(`${read("briefing-card.js")}\n${planLineFn}\n${stagedFn}\nthis.stagedDraftCard = stagedDraftCard;`, ctx);
  const card = ctx.stagedDraftCard({
    id: "st_slot_1",
    app: "google-gmail",
    app_title: "Gmail",
    account: "sam@work.example (work)",
    tool: "google-gmail__send_draft",
    sentence: "Magnus wants to send draft in Gmail.",
    input: { draft_id: "d1" },
    shown: { recipients: { to: ["bob@acme.com"] }, content: { subject: "Hi", body: "Hello" } },
    offered_scopes: ["once"],
    created_at: "2026-11-30T08:00:00Z",
  });
  assert.match(card, /Gmail · sam@work\.example \(work\)/, "stagedDraftCard stamps originating connected account");

  const tsSrc = read("tasks-schedules.js");
  assert.match(tsSrc, /name="allowed_accounts"/, "scheduleCadenceFields includes allowed_accounts input");
  assert.match(tsSrc, /data-schedule-accounts/, "scheduleView displays restricted allowed_accounts badge");
}

console.log("multi-account-slots-check: ok");
