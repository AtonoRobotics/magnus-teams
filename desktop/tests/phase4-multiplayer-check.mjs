// Phase 4 regression check: @<Collaborator>'s Magnus autocomplete,
// live thread-move status chips in sharedExtras, peer_ask Inbox cards,
// and shared_report destination picker in RoutineCatalogue.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../ui");
const read = f => fs.readFileSync(path.join(uiDir, f), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

const home = {
  id: "w1",
  name: "Launch",
  role: "member",
  me: "sam",
  me_name: "Sam",
  agent: { id: "agent:sam", name: "Sam's Magnus", mention: "Magnus" },
  members: [
    { id: "sam", name: "Sam", role: "member", online: true },
    { id: "dana", name: "Dana", role: "owner", online: true },
    { id: "guest1", name: "Gus", role: "guest", online: false },
  ],
  channels: [{ id: "c1", name: "general", project: null, mode: "mentions", notify: "all", unread: 0, mentions: 0, direct: null }],
  projects: [],
};

// 1. peerAgentChoices & ComposerCommands offer `@Dana's Magnus` (excluding guests and self),
//    while mentionChoices(home, "") preserves ["Magnus", "Dana", "Gus"] and mentionChoices(home, "dana'") offers "Dana's Magnus".
{
  const ctx = vm.createContext({
    esc,
    enc: encodeURIComponent,
    firstLine: s => String(s || "").split("\n")[0],
    statusLineSlot: (w, cls) => `<span class="${cls}">${esc(w.status_line)}</span>`,
    chip: s => `<span class="chip">${esc(s)}</span>`,
    sharedHref: (ws, p) => `#/shared/${ws}/c/${p.id}${p.thread ? `/t/${p.thread}` : ""}`,
    when: () => "1m ago",
    ICONS: { great: "", reply: "" },
    Shared: { home },
  });
  vm.runInContext(`${read("composer-commands.js")}\n${read("shared-chat.js")}\n${read("shared-conversation.js")}\nthis.__x = { ComposerCommands, mentionChoices, peerAgentChoices, sharedExtras, sharedWork };`, ctx);

  assert.deepEqual(Array.from(ctx.__x.mentionChoices(home, "").map(p => p.name)), ["Magnus", "Dana", "Gus"]);
  assert.deepEqual(Array.from(ctx.__x.mentionChoices(home, "dana'").map(p => p.name)), ["Dana's Magnus"]);
  assert.deepEqual(Array.from(ctx.__x.peerAgentChoices(home, "").map(p => p.name)), ["Dana's Magnus"], "guests have no Magnus to ask");

  const trig = ctx.__x.ComposerCommands.triggerAt("Hey @dana'", 10);
  assert.ok(trig && trig.query === "dana'", "ComposerCommands.triggerAt accepts apostrophe in @Dana's");
  const items = ctx.__x.ComposerCommands.items({ kind: "@", query: "dana", start: 4, end: 9 }, {
    mentions: q => ctx.__x.mentionChoices(home, q),
    peerAgents: q => ctx.__x.peerAgentChoices(home, q),
  });
  assert.ok(items.some(i => i.token === "@Dana's Magnus"), "ComposerCommands offers @Dana's Magnus in shared conversations");

  // 2. sharedExtras renders live thread-move status chip for long running work.
  const reader = { me: "sam", ws: "w1", channel: "c1", name: id => id, inThread: false };
  const work = ctx.__x.sharedWork({
    task_id: "t_long",
    title: "Audit Q4 numbers",
    text: "Audit Q4 numbers",
    status: "running",
    waiting_on: null,
    status_line: "Reading a page",
    requester: "dana",
    steps: 4,
    doing: "web_fetch",
    long: true,
    thread: "m1",
    started: "2026-11-30T08:00:00Z",
  }, reader);
  const extras = ctx.__x.sharedExtras({ id: "m1", work, reactions: {} }, reader);
  assert.match(extras, /data-thread-work="running"[^>]*>Moved to thread · working…<\/a>/, "long work renders live thread-move status chip on root message");
}

// 3. app-shell.js & app-inbox.js treat `peer_ask` as an actionable decision card.
{
  const shellSrc = read("app-shell.js");
  assert.match(shellSrc, /"peer_ask"/, "DECISION_KINDS includes peer_ask");

  const inboxSrc = read("app-inbox.js");
  assert.match(inboxSrc, /case "peer_ask":/, "app-inbox.js renders peer_ask decision card");
  assert.match(inboxSrc, /Let my Magnus answer/, "peer_ask card offers Let my Magnus answer primary action");
}

// 4. RoutineCatalogue offers shared_report destination selector when sharedProjects exist.
{
  const rcSrc = read("routine-catalogue.js");
  assert.match(rcSrc, /data-routine-shared=/, "RoutineCatalogue renders shared project report selector");
  assert.match(rcSrc, /with shared_report \(workspace /, "RoutineCatalogue appends shared_report instruction when a shared project is chosen");
}

console.log("phase4-multiplayer-check: ok");
