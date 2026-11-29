// The command menu (Ctrl or Cmd+K) and the one search. Every action in a
// workspace is reachable from here, and making a project or a channel is
// typing its name and pressing Enter.

/**
 * @typedef {{ group: string, label: string, hint?: string, run: Object }} SharedCommandItem
 */

/** A channel's name from what was typed, as the server makes it. */
function channelSlug(typed) {
  return String(typed || "").trim().replace(/^#/, "").split(/[^\p{L}\p{N}]+/u).filter(Boolean).map(w => w.toLowerCase()).join("-");
}

/**
 * What the menu offers for what was typed, where the person is.
 * @param {SharedHome} home @param {SharedPlace} place @param {string} q
 * @returns {SharedCommandItem[]}
 */
function commandsFor(home, place, q) {
  const t = String(q || "").trim(), low = t.toLowerCase(), out = [];
  const match = s => !low || String(s).toLowerCase().includes(low);
  const member = home.role !== "guest";
  const here = place.kind === "channel" ? home.channels.find(c => c.id === place.id) : null;
  const project = place.kind === "project" ? place.id : here?.project;
  if (t && member) {
    out.push({ group: "Create", label: `New project ${t}`, hint: "Gets a conversation, files, a task board and Magnus", run: { kind: "start", what: "project", name: t } });
    if (channelSlug(t)) out.push({ group: "Create", label: `New channel #${channelSlug(t)}`, run: { kind: "start", what: "channel", name: t } });
    out.push({ group: "Create", label: `New task: ${t}`, hint: project ? `On ${home.projects.find(p => p.id === project)?.name || "this project"}'s board` : "On the project's board", run: { kind: "task", title: t, project } });
    if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(t)) out.push({ group: "Create", label: `Invite ${t}`, run: { kind: "invite", email: t } });
    out.push({ group: "Ask Magnus", label: `Ask your Magnus: ${t}`, hint: here ? `In ${channelTitle(home, here)}, your Magnus shares its output` : "In a new chat of your own", run: { kind: "ask", text: t } });
  }
  for (const p of home.projects.filter(p => match(p.name))) out.push({ group: "Go to", label: p.name, hint: `Project · ${p.progress.done}/${p.progress.total} done`, run: { kind: "go", place: { kind: "project", id: p.id } } });
  for (const c of home.channels.filter(c => match(channelTitle(home, c)))) out.push({ group: "Go to", label: channelTitle(home, c), hint: c.mentions ? `${c.mentions} mentions` : c.unread ? `${c.unread} unread` : "", run: { kind: "go", place: { kind: "channel", id: c.id } } });
  for (const m of home.members.filter(m => m.id !== home.me && match(m.name))) out.push({ group: "Go to", label: m.name, hint: "Direct message", run: { kind: "dm", person: m.id } });
  const actions = [
    { label: "Activity: mentions and replies", run: { kind: "go", place: { kind: "activity" } } },
    { label: "People and invites", run: { kind: "go", place: { kind: "people" } } },
    { label: "Add people, remove them, or leave this shared project", run: { kind: "go", place: { kind: "people" } } },
    { label: "All projects", run: { kind: "hash", hash: "#/projects" } },
  ];
  if (here && !here.direct && member) {
    actions.push({ label: "Magnus here: answer only when mentioned", run: { kind: "set", what: "agent", body: { mode: "mentions" } } });
    actions.push({ label: "Magnus here: join when it can help", run: { kind: "set", what: "agent", body: { mode: "when_helpful" } } });
  }
  if (here) for (const [level, l] of [["all", "all messages"], ["mentions", "mentions only"], ["off", "off"]]) actions.push({ label: `Notifications here: ${l}`, run: { kind: "set", what: "notify", body: { level } } });
  if (here) actions.push({ label: `Mark ${channelTitle(home, here)} read`, run: { kind: "set", what: "read", body: {} } });
  for (const a of actions.filter(a => match(a.label))) out.push({ group: "Actions", ...a });
  if (t) out.push({ group: "Search", label: `Search everything for “${t}”`, hint: "Messages, files, tasks and knowledge", run: { kind: "go", place: { kind: "search", q: t } } });
  return out;
}

/** Search results as menu items. */
function foundItems(found, home) {
  const out = [];
  for (const m of found.messages || []) out.push({ group: "Found", label: firstLine(m.text), hint: `#${m.channel_name || "direct"} · ${home.members.find(x => x.id === m.sender)?.name || m.sender}`, run: { kind: "go", place: { kind: "channel", id: m.channel, thread: m.thread || undefined } } });
  for (const t of found.tasks || []) out.push({ group: "Found", label: t.title, hint: `Task · ${t.status}`, run: t.project ? { kind: "go", place: { kind: "project", id: t.project, tab: "board" } } : { kind: "none" } });
  for (const f of found.files || []) out.push({ group: "Found", label: f.name, hint: "File", run: f.project ? { kind: "go", place: { kind: "project", id: f.project, tab: "files" } } : { kind: "download", name: f.name } });
  for (const k of found.knowledge || []) out.push({ group: "Found", label: k.statement, hint: `Knowledge · ${k.kind}`, run: k.project ? { kind: "go", place: { kind: "project", id: k.project, tab: "knowledge" } } : { kind: "none" } });
  return out;
}

const SharedCommand = {
  async run(r) {
    const ws = Shared.ws, base = `/v1/workspaces/${enc(ws)}`, place = Shared.place;
    try {
      if (r.kind === "go") location.hash = sharedHref(ws, r.place);
      if (r.kind === "hash") location.hash = r.hash;
      if (r.kind === "start") {
        const made = await Server.workspaces.start(ws, { kind: r.what, name: r.name });
        await loadHome(ws);
        if (made.channel) location.hash = sharedHref(ws, { kind: "channel", id: made.channel });
        else if (made.project) location.hash = sharedHref(ws, { kind: "project", id: made.project });
      }
      if (r.kind === "dm") {
        const c = await Server.workspaces.direct(ws, { people: [r.person] });
        await loadHome(ws);
        location.hash = sharedHref(ws, { kind: "channel", id: c.id });
      }
      if (r.kind === "ask") {
        const here = place.kind === "channel" && Shared.home.channels.find(c => c.id === place.id);
        if (here) { await SharedChat.send(here.direct?.agent ? r.text : `@${Shared.home.agent.mention} ${r.text}`, place.thread || null); return; }
        // Outside a conversation it is a chat of one's own with one's Magnus.
        const sent = await Server.chat.send({ text: r.text });
        location.hash = sent?.thread ? `#/chat/${enc(sent.thread)}` : "#/chat/new";
      }
      if (r.kind === "task") { await Server.workspaces.addTask(ws, { title: r.title, project: r.project || undefined }); toast("Added to the board."); redrawSharedPanel(); }
      if (r.kind === "invite") { const x = await Server.workspaces.invite(ws, r.email); toast(inviteOutcome(r.email, x), 8000); }
      if (r.kind === "set" && place.kind === "channel") {
        await Server.channels.act(ws, place.id, r.what, r.body);
        await loadHome(ws);
        SharedChat.draw();
        toast("Done.");
      }
      if (r.kind === "download") await Magnus.download(`${base}/files/${enc(r.name)}`, r.name);
    } catch (err) { toast(err.message); }
  },
};

