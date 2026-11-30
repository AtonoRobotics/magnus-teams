// A shared conversation is the one conversation (chat-view.js) with several
// people in it: this file is only where its items come from, what each
// control does there, and what only several people have (who sent each
// message, @Magnus mentions, reactions, threads, the requester named on the
// agent's work, an answer only its requester sees, who is typing, a
// catch-up, and one's own Magnus whispering). A thread opens in the same
// view beside its conversation. The composer and the draft are the personal
// chat's (in memory only, gone at sign-out: #544); there is no button to ask
// the agent: mention it or name it.

/**
 * A channel's items as the server sends them: the personal chat's entries
 * (crates/magnus/src/chat_entry.rs, built in crates/magnus/src/shared/items.rs).
 * A request's work is a personal task row, with whom it is for and where it shows.
 * @typedef {{ task_id: string, title: string, text: string, status: "running"|"suspended"|"completed"|"failed"|"cancelled", waiting_on: ?string, status_line: ?string, requester: string, steps: number, doing: ?string, long: boolean, thread: ?string, started: string }} SharedWork
 * @typedef {{ id: string, name: string, media_type?: string, size?: number }} SharedFile
 * @typedef {{ id: string, kind: "message"|"answer"|"tasks"|"deleted", files?: SharedFile[], sender: string, requester?: ?string, text: string, thread: ?string, at: string, edited?: boolean, pinned?: boolean, reactions?: Object<string, string[]>, replies?: number, last_reply?: string, work?: SharedWork, tasks?: SharedWork[], from_run?: string, task?: string, task_id?: string, private?: boolean, deleted?: boolean, may?: May, for?: string }} SharedMessage
 * @typedef {{ messages: SharedMessage[], typing: string[], names: Object<string, string>, caps?: ConversationCaps }} SharedView
 * Who is reading, to read a channel's items into the chat view's kinds.
 * @typedef {{ me: string, ws: string, channel: string, name: (id: string) => string, inThread?: boolean }} SharedReader
 */

const SHARED_TYPING_PING_MS = 3000, SHARED_QUICK_REACTIONS = ["👍", "✅", "👀", "🎉"], SHARED_CATCH_UP_AFTER = 8, SHARED_PREVIEW_MAX_BYTES = 4 * 1024 * 1024;

/** A file name for a message: who wrote it and when, with nothing a name may not hold. */
function sharedFileStem(who, at) {
  return `${who} ${String(at || "").slice(0, 16).replace("T", " ").replace(":", "-")}`.replace(/[\/\0]/g, "-").trim().slice(0, 150);
}

/** An image as a data URL, for its preview. @param {File} file */
function sharedPreviewUrl(file) {
  return new Promise(ok => { const r = new FileReader(); r.onload = () => ok(String(r.result)); r.onerror = () => ok(null); r.readAsDataURL(file); });
}

/** A task's title as a card shows it: the ask, without the mention that made it. */
function workTitle(text) {
  const t = firstLine(text).replace(/^\s*@[\w.-]+[\s,:]*/, "").trim();
  return t ? t[0].toUpperCase() + t.slice(1) : firstLine(text);
}

/**
 * The agent's work on a request as the chat view's work row: the personal
 * chat's task row, with the requester named and its thread to open. Its
 * status is the task's, as the personal chat's tasks have.
 * @param {SharedWork} w @param {SharedReader} r @returns {ChatWork}
 */
function sharedWork(w, r) {
  const who = r.name(w.requester), status = w.status;
  // What it is doing comes in the server's words (crates/magnus/src/tool_registry), as a personal task's card has them.
  const line = status === "running" ? (w.status_line || (w.doing ? "Working" : "Thinking it through"))
    : status === "suspended" ? `Waiting for ${who} to answer an ask`
    : status === "completed" ? "Done" : status === "failed" ? `Could not finish${w.waiting_on ? `: ${w.waiting_on}` : ""}` : "Stopped";
  const needs = status === "suspended" && w.requester === r.me;
  const icon = needs ? "need" : { running: "working", suspended: "working", completed: "done" }[status] || "stopped";
  const sub = status === "running" ? statusLineSlot({ task_id: w.task_id, status_line: line }, "sub why") : `<span class="sub why">${esc(line)}</span>`;
  const thread = w.thread && !r.inThread ? sharedHref(r.ws, { kind: "channel", id: r.channel, thread: w.thread }) : undefined;
  return { id: w.task_id, status, icon, pill: needs ? `<span class="chip warn">Needs you</span>` : chip(status), title: workTitle(w.title), tip: thread ? "Open its thread" : workTitle(w.title), sub, by: who, requester: w.requester, href: thread, long: !!w.long };
}

/**
 * A channel's item as the chat view's entry. The server sends the personal
 * chat's entry (a person's message, the agent's answer, the tasks it began
 * with no words yet, or a deleted message's place): its words without the
 * files' lines, its files, and whom an answer is for by name (`for`). Here
 * only work is drawn as the chat view's work card.
 * @param {SharedMessage} m @param {SharedReader} r @returns {ChatEntry}
 */
function sharedEntry(m, r) {
  if (m.kind === "deleted") return { id: m.id, kind: "deleted", at: m.at, sender: m.sender, replies: m.replies, thread: m.thread };
  const work = m.work || (m.kind === "tasks" ? m.tasks?.[0] : undefined);
  return { ...m, kind: m.kind === "tasks" ? "work" : m.kind, files: m.files || [], work: work ? sharedWork(work, r) : undefined };
}

/** Collaborators' personal Magnus agents (`@Dana's Magnus`) for peer asks. */
function peerAgentChoices(home, partial) {
  if (!home || !Array.isArray(home.members)) return [];
  const q = String(partial || "").replace(/[\u2018\u2019]/g, "'").toLowerCase();
  return home.members
    .filter(m => m.id !== home.me && m.role !== "guest")
    .map(m => ({ id: `agent:${m.id}`, name: `${m.name}'s ${home.agent.mention}`, agent: true, peer: true, memberName: m.name, memberId: m.id }))
    .filter(p => !q || p.name.toLowerCase().startsWith(q) || p.memberName.toLowerCase().startsWith(q) || p.memberId.toLowerCase().startsWith(q))
    .slice(0, 6);
}

/** Who a partial @mention could be: your own Magnus first, then people (plus `@Name's Magnus` when typing `'`). */
function mentionChoices(home, partial) {
  const q = String(partial || "").replace(/[\u2018\u2019]/g, "'").toLowerCase();
  const peers = q.includes("'") || q.startsWith("agent:") ? peerAgentChoices(home, q.replace(/^agent:/, "")) : [];
  const all = [{ id: home.agent.id, name: home.agent.mention, agent: true }, ...home.members.filter(m => m.id !== home.me), ...peers];
  return all.filter(p => p.name.toLowerCase().startsWith(q) || p.id.toLowerCase().startsWith(q)).slice(0, 6);
}

/** How many people's faces a channel's header shows before "+N". */
const SHARED_HEAD_FACES = 4;

/**
 * Who is in a channel, at a glance: its people with who is here now, and
 * Magnus, which is in every channel.
 * @param {SharedHome} home @param {SharedChannel} c @param {?SharedProject} project
 */
function channelFaces(home, c, project) {
  const ids = c.direct ? c.direct.people : project ? [...new Set([project.owner, ...project.members])] : home.members.map(m => m.id);
  const people = ids.map(id => home.members.find(m => m.id === id)).filter(Boolean);
  const shown = people.slice(0, SHARED_HEAD_FACES), more = people.length - shown.length;
  const names = [...people.map(m => m.name), home.agent.mention].join(", ");
  return `<span class="shared-head-faces" title="${esc(names)}" aria-label="In this channel: ${esc(names)}">${shown.map(m => `<span class="shared-face${m.online ? " on" : ""}">${avatar(m.name)}</span>`).join("")}${more > 0 ? `<span class="small faint">+${more}</span>` : ""}${avatar(home.agent.name, true)}</span>`;
}

/** Minimal work-focused shared conversation header: faces, user's personal computer chip, Members chip, and quiet Auto-join toggle. */
function channelTools(home, c, project) {
  const helpful = c.mode === "when_helpful";
  const comp = typeof computerChip === "function" ? computerChip(App.computers) : "";
  const autoJoin = c.direct ? "" : `<button type="button" class="shared-autojoin-btn${helpful ? " on" : ""}" data-agent-toggle aria-pressed="${helpful}" ${home.role === "guest" ? "disabled" : ""} title="${helpful ? "Magnus auto-joins when helpful (click for @Magnus mentions only)" : "Magnus replies to @Magnus mentions (click to auto-join when helpful)"}">${helpful ? "Auto-join: On" : "Auto-join"}</button>`;
  const membersBtn = `<button type="button" class="shared-members-btn" data-open="shared:settings" aria-label="Members and project settings" title="Members and project settings">${icon("people")}<span>${home.members.length}</span></button>`;
  const creatorDel = !c.direct && home.role === "owner" ? `<button type="button" class="icon-btn" data-nav-del-shared="${esc(home.id)}" data-nav-del-name="${esc(home.name)}" title="Delete project" aria-label="Delete project">${icon("trash")}</button>` : "";
  const clearDm = c.direct ? `<button type="button" class="icon-btn" data-clear-conversation title="Delete conversation" aria-label="Delete conversation">${icon("trash")}</button>` : "";
  return `${channelFaces(home, c, project)}${comp}${autoJoin}${membersBtn}${creatorDel}${clearDm}`;
}

const SharedChat = {
  s: null,

  async open(root, ws, place) {
    const s = this.s = { ws, channel: place.id, thread: place.thread || null, root, view: { messages: [], typing: [], names: {} }, files: SharedChat.s?.files || {}, whispers: [], hidden: new Set(), lastRead: "", typedAt: 0, views: [] };
    const c = Shared.home.channels.find(x => x.id === s.channel);
    if (!c) { paint(root, `<p class="empty">This conversation is gone, or not yours to see.</p>`); return; }
    s.unreadAtOpen = c.unread;
    const view = await this.mount(root, s.thread);
    if (!view) return;
    s.views = [view];
    await this.refresh(true);
    $("textarea", root)?.focus({ preventScroll: true });
  },

  /** The one conversation (chat-view.js) on a shared conversation or one of its threads. */
  async mount(root, thread) {
    const s = this.s, home = Shared.home, c = home.channels.find(x => x.id === s.channel);
    const where = thread ? "Reply in thread" : c ? `Message ${channelTitle(home, c)}` : "Message";
    const guest = home.role === "guest";
    // The personal composer's model picker, first in the bar as there: a
    // member's request runs on their pick (decisions/2026-11-13-team-composer-model.md).
    const view = await Conversation.open(root, {
      conv: sharedConversation(s, thread), side: sharedComposer(s, thread), record: Conversation.draft({ ws: s.ws, channel: s.channel, thread }),
      placeholder: `${where}. Mention @${home.agent.mention} to have your Magnus help and share its output.`, label: where, mentions: true,
      bar: guest ? "" : `<label class="small whisper"><input type="checkbox" data-whisper> Only my Magnus sees this</label>`,
      // A guest's messages never start the agent, so there is no model to pick.
      noModel: guest ? "Guests chat here; only members can ask Magnus, so no model runs for you." : undefined,
      stale: () => s !== this.s,
    });
    if (view) $(".conv-head", view.section).onclick = e => this.headClick(e);
    return view;
  },

  async refresh(first = false) {
    const s = this.s;
    if (!s || !s.root?.isConnected) return;
    const [view, whispers] = await Promise.all([Server.channels.view(s.ws, s.channel), Shared.home.role === "guest" ? [] : Server.channels.whispers(s.ws, s.channel).catch(() => [])]);
    if (s !== this.s) return;
    s.view = view; s.whispers = whispers;
    await this.draw(first);
    const newest = view.messages.at(-1)?.at || "";
    if (newest && newest !== s.lastRead) { s.lastRead = newest; Server.channels.read(s.ws, s.channel).catch(() => {}); }
  },

  /** Draw the shared conversation again from what is held. */
  async draw() {
    const s = this.s, c = s && Shared.home.channels.find(x => x.id === s.channel);
    if (!c) return;
    await Promise.all(s.views.map(v => v.draw()));
  },

  /** Ask in this conversation, from outside its composer (Catch me up). */
  async send(text, thread) {
    const s = this.s, r = await Server.channels.post(s.ws, s.channel, { text, thread: thread || undefined });
    if (r.agent) toast("Your Magnus is on it.");
    if (r.limited) toast(r.limited, 8000);
    await this.refresh();
  },

  async headClick(e) {
    const s = this.s, t = e.target;
    if (t.closest("[data-agent-toggle]")) {
      const c = Shared.home.channels.find(x => x.id === s.channel);
      if (!c || Shared.home.role === "guest") return;
      const next = c.mode === "when_helpful" ? "mentions" : "when_helpful";
      await this.setting("agent", { mode: next }, x => { x.mode = next; });
      await this.draw();
      toast(next === "when_helpful" ? "Magnus will auto-join when helpful." : "Magnus will reply to @Magnus mentions.");
      return;
    }
    if (t.closest("[data-clear-conversation]")) await this.clear();
  },

  /** Off this conversation, now it is off the list: to the workspace's
   * first conversation still on it, else Shared projects. */
  away() {
    const s = this.s, next = firstChannel(Shared.home);
    location.hash = next && next !== s.channel ? sharedHref(s.ws, { kind: "channel", id: next }) : "#/projects";
  },

  /** Delete a direct conversation from the caller's own list and view. */
  async clear() {
    const s = this.s;
    if (!(await ask("Delete this conversation from your list? What it holds now is gone for you. The others in it keep theirs.", "Delete"))) return;
    try {
      await Server.channels.clear(s.ws, s.channel);
      await loadHome(s.ws);
      toast("Deleted from your list.");
      this.away();
    } catch (err) { toast(err.message); }
  },

  async setting(what, body, local) {
    const s = this.s, c = Shared.home.channels.find(x => x.id === s.channel);
    if (c) local(c);
    try { await Server.channels.act(s.ws, s.channel, what, body); } catch (err) { toast(err.message); await loadHome(s.ws); await this.draw(); }
  },
};
