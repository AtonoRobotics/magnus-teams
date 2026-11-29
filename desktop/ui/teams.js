// Shared projects: the routes into one, where its conversation opens, and
// what the rest of the shared code reads about it. The conversation is in
// team-chat.js, its views in the Canvas in shared-canvas.js (drawn with
// team-panel.js's parts) and its commands in team-command.js.
UI.team = '<circle cx="9" cy="8" r="3"/><path d="M3 20a6 6 0 0 1 12 0"/><path d="M16 5.5a3 3 0 0 1 0 5M18 14.5a6 6 0 0 1 3 5.5"/>';
const TEAM_FALLBACK_POLL_MS = 30000, TEAM_ROLES = ["guest", "member", "admin", "owner"];

/** A collaborator's standing as people read it: no Admin bureaucracy.
 * @param {string} r */
const teamRoleLabel = r => ({ owner: "Creator", admin: "Collaborator", member: "Collaborator", guest: "Guest" })[r] || r;

/**
 * @typedef {{ id: string, name: string, role: string, online: boolean }} TeamMember
 * @typedef {{ id: string, name: string, project: ?string, mode: "mentions"|"when_helpful", notify: "all"|"mentions"|"off", unread: number, mentions: number, direct: ?{ people: string[], agent: boolean }, archived?: boolean, deleted?: boolean }} TeamChannel
 * @typedef {{ id: string, name: string, owner: string, members: string[], progress: { done: number, total: number }, channels: string[] }} TeamProject
 * @typedef {{ spent_usd: number, limit_usd: ?number, channels: Object<string, { spent_usd: number, limit_usd: ?number }> }} TeamSpend
 * @typedef {{ name: string, title: string, roles: string[], signs_in: boolean, signed_in: boolean }} TeamApp
 * @typedef {{ id: string, name: string, role: string, me: string, me_name: string, agent: { id: string, name: string, mention: string }, members: TeamMember[], channels: TeamChannel[], projects: TeamProject[], computer: ?string, spend?: TeamSpend, apps?: TeamApp[] }} TeamHome
 * @typedef {{ kind: "home"|"channel"|"project"|"activity"|"search"|"people", id?: string, thread?: string, tab?: string, q?: string }} TeamPlace
 */

/** What the open workspace looks like now, kept between views so a switch paints at once. */
const Team = { ws: null, /** @type {?TeamHome} */ home: null, /** @type {TeamPlace} */ place: { kind: "home" }, homes: {}, avatars: {}, capabilities: {}, loop: 0, /** @type {?(() => void)} */ onWorkspaceEvent: null };

route(/^#\/teams$/, main => Projects.showList(main));
route(/^#\/join\/([^/]+)$/, (main, code) => joinTeam(main, code));
route(/^#\/team\/([^/]+)(\/.*)?$/, (main, ws, rest) => showTeam(main, ws, teamPlace(rest || "")), true);

/** Where a hash's tail points inside a workspace. Old links still land. */
function teamPlace(rest) {
  const decode = s => { try { return decodeURIComponent(s); } catch { return s; } };
  const [kind, id, sub, more] = rest.split("/").filter(Boolean).map(decode);
  if (!kind) return { kind: "home" };
  if (kind === "c" || kind === "channels") return { kind: "channel", id, thread: sub === "t" ? more : undefined };
  if (kind === "p") return { kind: "project", id, tab: sub || "overview" };
  if (kind === "activity") return { kind: "activity" };
  if (kind === "search") return { kind: "search", q: id || "" };
  if (kind === "people" || kind === "members") return { kind: "people" };
  if (kind === "files" || kind === "knowledge") return { kind: "project", id: "", tab: kind };
  return { kind: "home" };
}

/** The hash for a place in a workspace. */
function teamHref(ws, place) {
  const base = `#/team/${enc(ws)}`;
  if (place.kind === "home") return base;
  if (place.kind === "channel") return place.id ? `${base}/c/${enc(place.id)}${place.thread ? `/t/${enc(place.thread)}` : ""}` : base;
  if (place.kind === "project") return `${base}/p/${enc(place.id || "")}${place.tab && place.tab !== "overview" ? `/${place.tab}` : ""}`;
  if (place.kind === "search") return `${base}/search/${enc(place.q || "")}`;
  return `${base}/${place.kind}`;
}

async function joinTeam(main, code) {
  paint(main, `<p class="empty">Joining…</p>`);
  try { const r = await Server.workspaces.join(code); location.hash = `#/team/${enc(r.workspace)}`; }
  catch (err) { paint(main, `<div class="banner bad">${esc(err.message)}</div><p><a href="#/projects">Projects</a></p>`); }
}

/** An avatar: UserAvatar (photo/preset/initials) for people, or the agent's mark. */
function avatar(name, agent = false, personId = null) {
  if (!agent && typeof UserAvatar !== "undefined") {
    const id = personId || Team.home?.members?.find(m => m.name === name)?.id;
    const av = id ? Team.avatars[id] : null;
    if (av && av.kind !== "default") return UserAvatar.html(name, av, "sm");
  }
  const letters = agent ? "M" : String(name || "?").split(/\s+/).map(w => w[0]).join("").slice(0, 2).toUpperCase();
  return `<span class="team-avatar${agent ? " agent" : ""}" aria-hidden="true">${esc(letters)}</span>`;
}

/**
 * A name for anyone who speaks here: a member, or a member's own agent
 * (`agent:<person>`), "Samuel's Magnus".
 * @param {TeamHome} home @param {string} id
 */
function teamName(home, id) {
  const person = id.startsWith("agent:") ? id.slice("agent:".length) : null;
  if (person !== null) return person === home.me ? home.agent.name : `${home.members.find(m => m.id === person)?.name || person}'s ${home.agent.mention}`;
  return home.members.find(m => m.id === id)?.name || id;
}

/** A direct conversation's title: who else is in it, or the agent. */
function directName(home, c) {
  if (c.direct?.agent) return home.agent.name;
  const others = c.direct.people.filter(p => p !== home.me);
  return others.map(p => home.members.find(m => m.id === p)?.name || p).join(", ") || `${home.me_name} (you)`;
}

/** A shared conversation's title (clean name, no Slack `#` prefix). */
function channelTitle(home, c) { return c.direct ? directName(home, c) : c.name; }

/** The conversation a shared project opens on: the first with mentions, else general. */
function firstChannel(home) {
  const open = home.channels.filter(c => !c.direct && !c.archived && !c.deleted);
  return (open.find(c => c.mentions) || open.find(c => c.name === "general") || open[0] || home.channels.find(c => !c.archived && !c.deleted) || home.channels[0])?.id;
}

async function loadHome(ws) {
  const [home, caps] = await Promise.all([
    Server.workspaces.home(ws),
    Server.workspaces.capabilities ? Server.workspaces.capabilities(ws).catch(() => null) : Promise.resolve(null),
  ]);
  Team.homes[ws] = home;
  if (caps?.length) {
    Team.capabilities[ws] = caps;
    for (const m of caps) if (m.avatar) Team.avatars[m.id] = m.avatar;
  }
  if (Team.ws === ws) Team.home = home;
  if (typeof App !== "undefined" && App.shared?.ws === ws) App.shared.home = home;
  return home;
}

/** Maps a legacy #/team/:ws/... deep link to the unified Canvas view id. */
function sharedDeepLinkPanel(place) {
  if (place.kind === "people") return "shared:settings";
  if (place.kind === "activity") return "shared:activity";
  if (place.kind === "search") return `shared:search:${place.q || ""}`;
  if (place.kind === "project") {
    const tab = place.tab || "overview";
    if (tab === "files") return "shared:files";
    if (tab === "knowledge") return "shared:knowledge";
    if (tab === "members") return "shared:settings";
    if (tab === "board") return "shared:tasks";
    return null;
  }
  return null;
}

async function showTeam(main, ws, place) {
  if (place.kind === "home" && typeof Projects !== "undefined" && Projects.showShared) {
    return Projects.showShared(main, ws);
  }
  const hash = location.hash, loop = ++Team.loop;
  Team.ws = ws;
  App.thread = null;
  Team.home = Team.homes[ws] || await loadHome(ws);
  if (location.hash !== hash) return;
  const chId = (place.kind === "channel" && place.id) ? place.id : firstChannel(Team.home);
  const chanPlace = { kind: "channel", id: chId, thread: place.kind === "channel" ? place.thread : undefined };
  Team.place = place.kind === "channel" ? chanPlace : place;
  App.shared = { ws, channel: chId, project: Team.home.channels.find(x => x.id === chId)?.project || place.id || null, home: Team.home, panel: null };
  const syncNow = async () => {
    if (loop !== Team.loop || !main.isConnected || location.hash !== hash) return;
    try {
      await loadHome(ws);
      await TeamChat.refresh();
      if (typeof sidebar === "function") sidebar();
      if (typeof AuroraStage !== "undefined") AuroraStage.refresh();
      redrawSharedPanel();
    } catch (err) {
      if (err?.status === 404 && err?.body?.error === "no such workspace") return leftWorkspace(ws);
    }
  };
  Team.onWorkspaceEvent = () => { syncNow(); };
  if (typeof onLeave === "function") {
    onLeave(() => {
      Team.loop++;
      Team.onWorkspaceEvent = null;
      if (App.shared?.ws === ws) App.shared = null;
      App.redraw = null;
      if (typeof Panel !== "undefined" && String(Panel.what || "").startsWith("shared:")) closePanel(false);
    });
  }
  if (typeof sidebar === "function") sidebar();
  const deepPanel = sharedDeepLinkPanel(place);
  await TeamChat.open(main, ws, chanPlace);
  if (deepPanel && typeof openPanel === "function") openPanel(deepPanel, { auto: false });
  if (typeof AuroraStage !== "undefined") AuroraStage.refresh();
  const tick = async () => {
    if (loop !== Team.loop || !main.isConnected || location.hash !== hash) return;
    await syncNow();
    setTimeout(tick, TEAM_FALLBACK_POLL_MS);
  };
  setTimeout(tick, TEAM_FALLBACK_POLL_MS);
}

/** Draw the open shared view again, when one is open: after a change made
 * from the conversation, such as a task put on the board. */
function redrawSharedPanel() {
  if (typeof Panel !== "undefined" && String(Panel.what || "").startsWith("shared:")) drawPanel();
}

/** The workspace is no longer the person's: back to the list, saying so. */
function leftWorkspace(ws) {
  toast("That shared project is no longer yours to open: it was deleted, or you are no longer in it.", 6000);
  leftWorkspaceQuietly(ws);
}

/**
 * @typedef {{ added?: string, already?: boolean, no_password?: boolean, invited?: string, emailed?: boolean, mail?: boolean, email_error?: ?string, link?: ?string, path?: string, code?: string }} TeamInvited
 */

/** A link the server gave: whole when it knows its public address, else below the address this app talks to. @param {TeamInvited} r */
function serverLink(r) {
  if (r.link) return r.link;
  const base = (globalThis.App?.appliance || location.origin).replace(/\/$/, "");
  return `${base}${r.path || ""}`;
}

/** What inviting `email` did, said plainly: in at once, emailed, or the link to send when no email went. @param {string} email @param {TeamInvited} r */
function inviteOutcome(email, r) {
  if (r.added && r.no_password && r.emailed) return `${email} is in. They have not chosen a password yet, so we emailed them a link to choose one.`;
  if (r.added && r.no_password) {
    const why = r.email_error ? `The email could not be sent (${r.email_error}).` : r.mail === false ? "This server does not send email yet." : "No email went.";
    return `${email} is in, but has not chosen a password yet. ${why} Send them this link to choose one: ${serverLink(r)}`;
  }
  if (r.added) return r.already ? `${email} is already in this workspace.` : `${email} is in. The workspace is in their app now.`;
  if (r.emailed) return `Invitation emailed to ${email}. They join when they choose their password.`;
  const why = r.email_error ? `The email to ${email} could not be sent (${r.email_error}).` : r.mail === false ? "This server does not send email yet, so nothing was emailed." : `No email went to ${email}.`;
  return `${why} Send them this link yourself: ${serverLink(r)}`;
}
