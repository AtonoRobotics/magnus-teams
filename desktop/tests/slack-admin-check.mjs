// Admin › Connectors › Magnus in Slack: with a public address, Add to Slack
// and the addresses to give Slack; in Socket Mode, only the app-level token
// is needed, the app manifest is copied, and the admin pastes a
// workspace's bot token instead. Each workspace has a report channel,
// picked from the channels Magnus is in.
import assert from "node:assert/strict";
import vm from "node:vm";
import { load, node, refused, same } from "./admin-harness.mjs";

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

// The report channel: picked from the channels Magnus is in, set and cleared.
{
  const rooms = { channels: [{ id: "G2", name: "ops" }, { id: "C1", name: "reports" }] };
  const status = { enabled: true, socket: true, app_token: true, public: false, signing_secret: false, client_secret: false, workspaces: [{ ...workspace, report: { id: "C1", name: "reports" } }] };
  const { ctx, el } = await card(status, { "GET /v1/slack/workspaces/T1/channels": rooms, "PUT /v1/slack/workspaces/T1/report": status });
  assert.match(el.html, /<label for="slack-report-T1">Report channel<\/label>/);
  assert.match(el.html, /<select id="slack-report-T1" data-slack-report="T1"><option value="">None<\/option><option value="G2">#ops<\/option><option value="C1" selected>#reports<\/option><\/select>/);
  ctx.calls.length = 0;
  await el.onchange({ target: node({ "data-slack-report": "T1", value: "G2" }) });
  same(ctx.calls[0], ["PUT", "/v1/slack/workspaces/T1/report", { channel: "G2" }]);
  assert.ok(ctx.toasts.includes("Reports go to that channel now."), ctx.toasts.join("; "));
  ctx.calls.length = 0;
  await el.onchange({ target: node({ "data-slack-report": "T1", value: "" }) });
  same(ctx.calls[0], ["PUT", "/v1/slack/workspaces/T1/report", { channel: null }], "None clears it");
  ctx.calls.length = 0;
  await el.onchange({ target: node({ "data-slack-token": "" }) });
  assert.equal(ctx.calls.length, 0, "a change elsewhere picks nothing");

  // Slack will not list the channels (the app lacks the scopes): the card says why and keeps the one chosen.
  const why = "Magnus's Slack app needs the channels:read and groups:read scopes: add them in the app's settings and reinstall it";
  const r = await card(status, { "GET /v1/slack/workspaces/T1/channels": refused(409, { error: why }) });
  assert.ok(r.el.html.includes("needs the channels:read and groups:read scopes"), r.el.html);
  assert.match(r.el.html, /<option value="C1" selected>#reports<\/option>/);
  // Magnus is in no channel yet.
  const none = await card({ ...status, workspaces: [workspace] }, { "GET /v1/slack/workspaces/T1/channels": { channels: [] } });
  assert.match(none.el.html, /Invite @Magnus to a channel in Slack to pick it here\./);
}

// Off: nothing shows.
{
  const { el } = await card({ enabled: false });
  assert.equal(el.html, "");
}

console.log("slack-admin-check: ok");
