// Regression tests for Stage 2 self-shrinking approval pattern UI & rules display.
import assert from "node:assert/strict";
import { readAppBundle } from "./app-bundle.mjs";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const ui = name => readFileSync(join(here, "../ui", name), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);

const sandbox = { esc };
sandbox.globalThis = sandbox;
vm.runInNewContext(`${ui("asks.js")}\n${ui("rules.js")}`, sandbox);

const baseItem = {
  id: "i_pat",
  kind: "approval",
  tier: "irreversible",
  summary: "Send email to alice@acme.example.",
  person: "alice",
  ask: {
    sentence: "Magnus wants to send in Gmail, to alice@acme.example.",
    offers: ["allow", "allow_always", "dont_allow"],
    always_patterns: [
      { id: "exact", label: "Always allow send to alice@acme.example", tool: "gmail__send", destinations: ["alice@acme.example"], summary: "Always allow gmail__send to alice@acme.example" },
      { id: "domain:@acme.example", label: "Always allow send to @acme.example", tool: "gmail__send", destinations: ["@acme.example"], summary: "Always allow gmail__send to @acme.example" },
    ],
    allow_scope: "task",
    conversation: "t1",
    destinations: ["alice@acme.example"],
  },
  details: {
    tool: "gmail__send",
    app: "gmail",
    input: { to: "alice@acme.example", subject: "Hi", body: "Body" },
    destinations: { recipients: { to: ["alice@acme.example"] }, content: { subject: "Hi" } },
    rule: "agent:auto_review",
    why: "secret reasoning",
    taint: { untrusted: true, private: true },
    reason: "outside_request",
  },
};

const card = sandbox.askCard(baseItem, true);
assert.match(card, /class="ask-patterns" data-ask-patterns="i_pat"/, "renders .ask-patterns container");
assert.match(card, /data-decision="approve:always"/, "pattern chip submits approve:always");
assert.match(card, /data-pattern-id="domain:@acme\.example"/, "pattern chip includes data-pattern-id");
assert.match(card, /data-offer="allow_always_pattern"[^>]*data-risk="irreversible"/, "high-risk pattern chip carries data-risk");
assert.doesNotMatch(card, /data-pattern-id="exact"/, "exact pattern is not duplicated in extra pattern chips");
for (const hidden of ["secret reasoning", "outside_request", "untrusted", "agent:auto_review"]) {
  assert.ok(!card.includes(hidden), `card leaked hidden field ${hidden}`);
}

assert.doesNotMatch(sandbox.askCard(baseItem, false), /data-ask-patterns/, "no pattern buttons shown when viewer cannot respond");

const app = readAppBundle();
assert.match(app, /if \(btn\.dataset\.patternId\) body\.pattern_id = btn\.dataset\.patternId;/, "app-inbox.js sends body.pattern_id on pattern chip click");
assert.equal(sandbox.ruleMatchText({ connector: "github", tool: "*:reversible", destinations: ["atonorobotics/*"], once: false, effect: "allow" }), "reversible writes in github to atonorobotics/*");

console.log("rule-patterns-check: ok");
