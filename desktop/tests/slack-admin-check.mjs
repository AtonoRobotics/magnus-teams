// Admin › Connectors › Magnus in Slack: with a public address, Add to Slack
// and the addresses to give Slack; in Socket Mode, only the app-level token
// is needed, the app manifest is copied, and the admin pastes a
// workspace's bot token instead.
import assert from "node:assert/strict";
import vm from "node:vm";
import { load, node, same } from "./admin-harness.mjs";

const workspace = { id: "T1", name: "Acme", by: "Sam", at: "2026-11-29T00:00:00Z" };
const urls = { events: "https://m.example/slack/events", interactivity: "https://m.example/slack/interactivity", redirect: "https://m.example/oauth/slack/install" };

/** Draw the card from `status`; the element and the context it ran in. */
async function card(status, more = {}) {
  const ctx = load("channels.js", { "GET /v1/slack": status, ...more });
  const el = node({ "data-slack-admin": "" });
  vm.runInContext("globalThis.Magnus.openExternal = async u => { globalThis.opened = u; };", ctx);
  ctx.box = el;
  await vm.runInContext("Channels.slackAdmin(globalThis.box)", ctx);
  return { ctx, el };
}

// Events posted to a public address.
{
  const { el } = await card({ enabled: true, socket: false, app_token: false, public: true, signing_secret: false, client_secret: true, workspaces: [workspace], urls });
  assert.match(el.html, /Still needed: the signing secret \(slack_signing_secret\)\./);
  assert.match(el.html, /data-slack-add disabled/, "Add to Slack works without the signing secret");
  assert.match(el.html, /slack\/events/, "the events address is not shown");
  assert.doesNotMatch(el.html, /data-slack-token/, "a token is asked for outside Socket Mode");
}

// Socket Mode: no public address and no signing secret needed.
{
  const status = { enabled: true, socket: true, app_token: false, public: false, signing_secret: false, client_secret: false, workspaces: [] };
  let { el } = await card(status);
  assert.match(el.html, /Still needed: the app-level token \(slack_app_token\)\./);
  assert.doesNotMatch(el.html, /public address|signing secret|client secret/, "Socket Mode asks for what it does not use");
  assert.match(el.html, /data-slack-paste disabled/);
  assert.doesNotMatch(el.html, /data-slack-add/, "Add to Slack needs a public address");

  const added = { ...status, app_token: true, workspaces: [workspace] };
  const r = await card({ ...status, app_token: true }, { "POST /v1/slack/workspaces": added });
  el = r.el;
  assert.doesNotMatch(el.html, /Still needed/);
  assert.match(el.html, /data-slack-paste>/, "Add workspace is off with the token in the vault");
  assert.match(el.html, /type="password"/, "the bot token is shown as typed");
  const input = node({ "data-slack-token": "", value: "  xoxb-123  " });
  el.querySelector = sel => (sel === "[data-slack-token]" ? input : null);
  await el.onclick({ target: node({ "data-slack-paste": "" }) });
  same(r.ctx.calls.find(c => c[0] === "POST"), ["POST", "/v1/slack/workspaces", { bot_token: "xoxb-123" }]);
  assert.ok(r.ctx.toasts.includes("Magnus is in that workspace now."), r.ctx.toasts.join("; "));

  vm.runInContext("globalThis.navigator.clipboard = { writeText: async t => { globalThis.copied = t; } };", r.ctx);
  r.ctx.calls.length = 0;
  await el.onclick({ target: node({ "data-slack-manifest": "" }) });
  same(r.ctx.calls[0], ["GET", "/v1/slack/manifest", undefined]);
  assert.equal(typeof r.ctx.copied, "string", "the manifest was not copied");

  input.value = " ";
  const before = r.ctx.calls.length;
  await el.onclick({ target: node({ "data-slack-paste": "" }) });
  assert.equal(r.ctx.calls.filter(c => c[0] === "POST").length, r.ctx.calls.slice(0, before).filter(c => c[0] === "POST").length, "an empty token was sent");
  assert.ok(r.ctx.toasts.includes("Paste the Bot User OAuth Token first."));
}

// Off: nothing shows.
{
  const { el } = await card({ enabled: false });
  assert.equal(el.html, "");
}

console.log("slack-admin-check: ok");
