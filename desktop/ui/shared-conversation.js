// A shared conversation, or one of its threads, as a source of the one
// conversation (chat-view.js) and the one composer (chat-composer.js). It says only
// where the items come from, what each control does there (the workspace's
// routes, which keep its rules), and what several people add: who sent each
// message, reactions, replies and threads, the requester named, an answer
// only its requester sees, who is typing, a catch-up and one's own Magnus
// whispering.

/** @param {any} s SharedChat's state @param {?string} thread @returns {SharedReader} */
function sharedReader(s, thread) {
  return {
    me: Shared.home.me, ws: s.ws, channel: s.channel, inThread: !!thread,
    name: id => s.view.names?.[id] || speakerName(Shared.home, id),
  };
}

/**
 * Where a shared file's preview is kept: the same name in another shared
 * project, or another project's channel, is another file.
 * @param {string} ws @param {?string|undefined} project @param {string} name
 */
function sharedPreviewKey(ws, project, name) {
  return JSON.stringify([ws, project || "", name]);
}

/**
 * The work in a channel the viewer may stop: running, and asked by them.
 * Another person's request is theirs to stop.
 * @param {ChatEntry[]} entries @param {string} me
 */
function sharedRunningIds(entries, me) {
  return [...new Set(entries.filter(e => e.work?.id && e.work.status === "running" && e.work.requester === me).map(e => e.work.id))];
}

/**
 * The composer's side in a channel. A file is held here until the message
 * goes: a message to the channel puts it in the workspace's files and names
 * it; a whisper takes it to one's own Magnus as a personal chat's file (the
 * person's own library), so it never reaches the shared Files
 * (decisions/2026-11-23-one-request-shape-for-shared-conversations.md).
 * @param {any} s @param {?string} thread @returns {ComposerConversation}
 */
function sharedComposer(s, thread) {
  /** The files as the person chose them, or an error to attach one again. @param {Array<{ uid: string, name: string }>} files @returns {File[]} */
  const originals = files => files.map(f => {
    const file = MessageDrafts.originals.get(f.uid);
    if (!file) throw new Error(`Attach ${f.name} again.`);
    return file;
  });
  return {
    upload: async file => ({ id: file.name, name: file.name, media_type: file.type, size: file.size }),
    stopRun: ids => Conversation.stop(ids, () => SharedChat.refresh()),
    send: async ({ text, files, form, record }) => {
      const chosen = originals(files);
      if ($("[data-whisper]", form)?.checked) {
        const mine = await upload(chosen);
        await Server.channels.post(s.ws, s.channel, { text, thread: thread || undefined, whisper: true, files: mine.map(f => f.id), model: chosenModel(form) });
        return async () => { toast("Your Magnus is on it. Only you will see its answer."); await SharedChat.refresh(); };
      }
      const project = Shared.home.channels.find(x => x.id === s.channel)?.project;
      for (const file of chosen) {
        await Magnus.putBytes(`/v1/workspaces/${enc(s.ws)}/files/${enc(file.name)}${project ? `?project=${enc(project)}` : ""}`, new Uint8Array(await file.arrayBuffer()));
        if (file.type?.startsWith("image/") && file.size <= SHARED_PREVIEW_MAX_BYTES) s.files[sharedPreviewKey(s.ws, project, file.name)] = await sharedPreviewUrl(file);
      }
      const full = [text, ...files.map(f => `📎 ${f.name}`)].join("\n");
      const r = await Server.channels.post(s.ws, s.channel, { text: full, thread: thread || undefined, model: Shared.home.role === "guest" ? undefined : chosenModel(form) });
      if (!r?.agent && record) record.pendingRun = false;
      return async () => {
        if (r.agent) toast("Your Magnus is on it.");
        else if (Array.isArray(r?.peer_asked) && r.peer_asked.length) toast("Asked their Magnus — queued in their Inbox for approval.");
        if (r.limited) toast(r.limited, 8000);
        await SharedChat.refresh();
      };
    },
    refresh: () => SharedChat.refresh(),
    mentions: partial => mentionChoices(Shared.home, partial),
    peerAgents: partial => typeof peerAgentChoices === "function" ? peerAgentChoices(Shared.home, partial) : [],
    typed: () => { if (Date.now() - s.typedAt > SHARED_TYPING_PING_MS) { s.typedAt = Date.now(); Server.channels.typing(s.ws, s.channel).catch(() => {}); } },
  };
}

/**
 * What a channel has beside its items, as the server says (`caps` on its
 * view). An older server's view does not say, and a channel has all of it.
 * @param {any} s SharedChat's state @returns {ConversationCaps}
 */
function sharedCaps(s) {
  return s.view?.caps || { several: true, reactions: true, pins: true, threads: true, whisper: Shared.home.role !== "guest", typing: true };
}

/**
 * React and Reply in thread: a channel's own controls, first in the row,
 * each where the channel has it.
 * @param {ChatEntry} e @param {boolean} inThread @param {ConversationCaps} [caps]
 */
function sharedLead(e, inThread, caps = { reactions: true, threads: true }) {
  const button = (a, label, attrs, cls = "icon") => `<button class="${cls}" ${attrs} aria-label="${label}" data-tooltip="${label}"><svg viewBox="0 0 24 24" aria-hidden="true">${ICONS[a]}</svg></button>`;
  const reactId = `shared-react-${enc(e.id)}`;
  const react = `<div class="message-menu-wrap">${button("great", "Add a reaction", `data-menu="${esc(reactId)}" aria-haspopup="menu" aria-expanded="false" aria-controls="${esc(reactId)}"`, "icon menu-trigger")}
    <div id="${esc(reactId)}" class="action-menu reactions" role="menu" aria-label="Reactions" aria-orientation="horizontal" hidden>${SHARED_QUICK_REACTIONS.map(x => `<button role="menuitem" tabindex="-1" data-react="${x}" aria-label="React ${x}">${x}</button>`).join("")}</div></div>`;
  return (caps.reactions ? react : "") + (inThread || !caps.threads ? "" : button("reply", "Reply in thread", "data-reply"));
}

/**
 * Under a message: its reactions, live thread-move status chip for long work,
 * and the replies that hang from it.
 * @param {ChatEntry} e @param {SharedReader} r @param {number} [count] in a thread, how many replies its first message has
 */
function sharedExtras(e, r, count) {
  const reactions = Object.entries(e.reactions || {}).map(([x, people]) => `<button class="reaction${people.includes(r.me) ? " on" : ""}" data-react="${esc(x)}" aria-pressed="${people.includes(r.me)}" title="${esc(people.map(r.name).join(", "))}">${esc(x)} ${people.length}</button>`).join("");
  const threadMove = !r.inThread && e.work?.long && e.work?.href
    ? `<a class="replies small chip${e.work.status === "running" || e.work.status === "suspended" ? " run" : ""}" href="${esc(e.work.href)}" data-thread-work="${esc(e.work.status)}" data-open-thread="${esc(e.id)}">${e.work.status === "running" ? "Moved to thread · working…" : e.work.status === "suspended" ? "Moved to thread · waiting" : "Moved to thread · answered"}</a>`
    : "";
  const replies = !r.inThread && e.replies ? `<a class="replies small" href="${sharedHref(r.ws, { kind: "channel", id: r.channel, thread: e.id })}" data-open-thread="${esc(e.id)}">${e.replies} ${e.replies === 1 ? "reply" : "replies"}${e.last_reply ? ` · last ${esc(when(e.last_reply))}` : ""}</a>` : "";
  const counted = count === undefined ? "" : `<div class="small faint thread-count">${count} ${count === 1 ? "reply" : "replies"}</div>`;
  return `${reactions ? `<div class="reactions">${reactions}</div>` : ""}${threadMove}${replies}${counted}`;
}

/**
 * A channel (thread null) or one of its threads, as a conversation.
 * @param {any} s SharedChat's state @param {?string} thread @returns {ChatConversation}
 */
function sharedConversation(s, thread) {
  const r = sharedReader(s, thread), transport = sharedTransport(s, r);
  const channel = () => Shared.home.channels.find(x => x.id === s.channel);
  const replies = () => s.view.messages.filter(m => m.thread === thread);
  return {
    me: Shared.home.me, agentName: Shared.home.agent.name, name: r.name,
    names: () => [Shared.home.agent.mention, ...Shared.home.members.map(m => m.name)],
    get hello() { return thread ? "This thread is empty." : `No messages yet. Mention @${Shared.home.agent.mention} to ask your Magnus for anything.`; },
    voice: e => `shared:${e.id}`,
    load: async () => {
      const all = s.view.messages;
      const list = thread ? [all.find(m => m.id === thread), ...replies()].filter(Boolean) : all.filter(m => !m.thread);
      return list.map(m => sharedEntry(m, r));
    },
    prepare: async (entries, view) => {
      Conversation.track(view, sharedRunningIds(entries, Shared.home.me), entries.length > 0, () => SharedChat.refresh());
      const c = channel();
      if (!c) return;
      const project = Shared.home.projects.find(p => p.id === c.project);
      paint($(".conv-head", view.section), thread
        ? ChatView.head({ title: "Thread", where: `<a href="${sharedHref(s.ws, { kind: "channel", id: s.channel })}">← ${esc(channelTitle(Shared.home, c))}</a>`, tools: channelTools(Shared.home, c, project) })
        : ChatView.head({ title: channelTitle(Shared.home, c), where: c.direct ? "" : `<a href="#/shared/${enc(s.ws)}">${esc(project ? project.name : Shared.home.name)}</a>`, tools: channelTools(Shared.home, c, project) }));
    },
    // Retry and Feedback are for who asked the agent; what only they may see
    // is not shown to or saved for the others, and the server holds to that too.
    describe: e => {
      if (e.kind === "work" || e.kind === "deleted") return null;
      const agent = e.kind === "answer";
      return { mine: e.sender === Shared.home.me, agent, readable: agent, pinned: !!e.pinned, may: e.may };
    },
    caps: () => sharedCaps(s),
    file: f => {
      const img = s.files[sharedPreviewKey(s.ws, channel()?.project, f.name)];
      return `<div class="fprev"><span class="glimpse" aria-hidden="true">${img ? `<img alt="" src="${esc(img)}">` : icon("file")}</span><span class="fchip"><span>${esc(f.name)}</span> <button class="link small" data-file-download="${esc(f.name)}" aria-label="Download ${esc(f.name)}">Download</button></span></div>`;
    },
    lead: e => e.kind === "deleted" ? "" : sharedLead(e, !!thread, sharedCaps(s)),
    extras: e => sharedExtras(sharedCaps(s).reactions ? e : { ...e, reactions: {} }, r, thread && e.id === thread ? replies().length : undefined),
    note: e => e.private && e.requester === Shared.home.me && e.task_id ? `<div class="small faint private-note">Only you can see this. <button class="link small" data-share-answer="${esc(e.task_id)}">Post it to the thread</button></div>` : "",
    before: () => !thread && s.unreadAtOpen >= SHARED_CATCH_UP_AFTER && Shared.home.role !== "guest" ? `<button type="button" class="chip run" data-catch-up>Catch me up: ${s.unreadAtOpen} new</button>` : "",
    beforeItem: (_e, i, entries) => !thread && s.unreadAtOpen > 0 && i === Math.max(0, entries.length - s.unreadAtOpen)
      ? `<div class="shared-unread-divider" role="separator"><span>New messages</span></div>` : "",
    after: () => thread ? "" : s.whispers.filter(w => !w.shared && !s.hidden.has(w.task)).map(whisperHtml).join(""),
    status: () => {
      if (thread || !sharedCaps(s).typing) return "";
      // People typing, by name.
      const who = s.view.typing || [];
      return who.length ? `${esc(who.join(", "))} ${who.length === 1 ? "is" : "are"} typing…` : "";
    },
    actions: (e, view, b, el) => MessageControls.adapter(e, view, b, el, transport),
    click: (ev, view) => sharedClick(s, ev, view),
  };
}

/**
 * Where a channel's message actions go: the workspace's routes, which find
 * the message as this person sees it and keep the workspace's rules.
 * Delete takes a message away for everyone, and it cannot be brought back;
 * Edit changes it in place, marked edited; Share quotes it to another
 * member of the workspace; Branch quotes it into a new private chat, unsent;
 * Save puts it in the workspace's files; reactions are emoji everyone sees.
 * @param {any} s SharedChat's state @param {SharedReader} r @returns {ChatTransport}
 */
function sharedTransport(s, r) {
  const home = () => Shared.home, at = id => `/v1/workspaces/${enc(s.ws)}/channels/${enc(s.channel)}/messages/${enc(id)}`;
  const who = e => r.name(e.sender);
  const asked = x => { if (x.agent) toast("Your Magnus is on it."); if (x.limited) toast(x.limited, 8000); };
  return {
    text: e => String(e.text || ""),
    resend: (e, text) => Server.messages.edit(s.ws, s.channel, e.id, [text, ...(e.files || []).map(f => `📎 ${f.name}`)].join("\n")),
    retry: async e => asked(await Server.messages.retry(s.ws, s.channel, e.id)),
    branch: e => { App.appSearch = `From the shared chat, ${who(e)} wrote:\n${String(e.text || "").split("\n").map(l => `> ${l}`).join("\n")}\n\n`; location.hash = "#/chat/new"; },
    people: async () => home().members.filter(x => x.id !== home().me),
    nobody: "Nobody else is in this workspace.",
    share: (e, to) => Server.messages.share(s.ws, s.channel, e.id, to),
    exportPath: e => `${at(e.id)}/export`,
    exportName: e => `${sharedFileStem(who(e), e.at)}.md`,
    save: e => Server.messages.save(s.ws, s.channel, e.id),
    // No shared route writes a spoken script: the answer is read as written.
    script: e => String(e.text || ""),
    feedback: e => ({ task: e.task_id, verdict: null }),
    task: async () => { throw new Error("Tasks belong to your own Magnus. Use Branch to take this into a chat of your own."); },
    pin: e => Server.messages.pin(s.ws, s.channel, e.id, !e.pinned),
    deleting: "Delete this message for everyone? It cannot be brought back.",
    remove: e => Server.messages.remove(s.ws, s.channel, e.id),
    after: () => SharedChat.refresh(),
  };
}

/**
 * One's own Magnus answering in private. While it runs it is working; once
 * its run ended with an answer, the answer can be shared; once it ended
 * without one, why it stopped (`held_because`) is what it says.
 * @param {{task: string, text?: ?string, done?: boolean, held_because?: ?string}} w
 */
function whisperHtml(w) {
  const stopped = w.done && !w.text;
  const body = w.text || (stopped ? w.held_because || "Stopped without an answer." : "Working on it…");
  const held = w.held_because && w.text ? `<div class="small bad">Held for you to check: ${esc(w.held_because)}</div>` : "";
  const acts = w.done ? `<div class="row">${w.text ? `<button class="primary" data-whisper-share="${esc(w.task)}">Share</button>` : ""}<button data-not-now="${esc(w.task)}">${w.text ? "Not now" : "Dismiss"}</button></div>` : "";
  return `<div class="entry them" data-whisper="${esc(w.task)}"><div class="msg magnus whisper"><div class="small faint byline"><strong>Your Magnus</strong> · only you can see this</div>${held}<div class="pre">${esc(body)}</div>${acts}</div></div>`;
}

/** A channel's own buttons: reactions, threads, files, private answers, whispers, catch-up. */
async function sharedClick(s, ev, view) {
  const t = ev.target, home = Shared.home, base = `/v1/workspaces/${enc(s.ws)}`;
  const run = async f => { try { await f(); } catch (err) { toast(err.message); } };
  if (t.closest("[data-catch-up]")) { s.unreadAtOpen = 0; return run(() => SharedChat.send(`@${home.agent.mention} catch me up on what I missed here`, null)); }
  if (t.closest("[data-file-download]")) { const n = t.closest("[data-file-download]").dataset.fileDownload; return run(() => Magnus.download(`${base}/files/${enc(n)}`, n)); }
  if (t.closest("[data-share-answer]")) return run(async () => { await Server.workspaces.shareAnswer(s.ws, t.closest("[data-share-answer]").dataset.shareAnswer); await SharedChat.refresh(); });
  if (t.closest("[data-whisper-share]")) return run(async () => { await Server.workspaces.shareWhisper(s.ws, t.closest("[data-whisper-share]").dataset.whisperShare); await SharedChat.refresh(); });
  if (t.closest("[data-not-now]")) { s.hidden.add(t.closest("[data-not-now]").dataset.notNow); return view.draw(); }
  if (t.closest("[data-open-thread]")) { ev.preventDefault(); location.hash = sharedHref(s.ws, { kind: "channel", id: s.channel, thread: t.closest("[data-open-thread]").dataset.openThread }); return; }
  const msg = t.closest("[data-entry]")?.dataset.entry, e = view.entries.find(x => x.id === msg);
  if (!e) return;
  if (t.closest("[data-reply]")) { location.hash = sharedHref(s.ws, { kind: "channel", id: s.channel, thread: msg }); return; }
  const r = t.closest("[data-react]");
  if (r) {
    const emoji = r.dataset.react, on = !(e.reactions?.[emoji] || []).includes(home.me);
    return run(async () => { await Server.channels.react(s.ws, s.channel, msg, emoji, on); await SharedChat.refresh(); });
  }
}
