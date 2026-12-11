// Channels: other places a person reaches their own Magnus (Telegram and
// Slack). The Settings card shows each channel the server offers, with
// Connect or Link, or Unlink, and `Channels` is what the onboarding screen
// calls too. Admin's Connectors section shows Magnus's Slack app, with Add
// to Slack, or in Socket Mode a place to paste its bot token, and each
// workspace's report channel (`Channels.slackAdmin`).
"use strict";

/** @typedef {{id: string, configured: boolean, available: boolean, linked: boolean, account?: string, report?: string}} ChannelRow */
/** @typedef {{linked: boolean, account?: string, url?: string}} SlackLink */
/** @typedef {{id: string, name: string}} SlackRoom */
/** @typedef {{id: string, name: string, by: string, at: string, report?: ?SlackRoom}} SlackWorkspace */
/** @typedef {{enabled: boolean, socket: boolean, app_token: boolean, public: boolean, signing_secret: boolean, client_secret: boolean, workspaces: SlackWorkspace[], urls?: {events: string, interactivity: string, redirect: string}}} SlackAdmin */

/** A channel's name and what the person reads about it before connecting. */
const CHANNEL_TEXT = {
  telegram: { title: "Telegram", about: "Write to Magnus, send voice notes and files, and answer approvals from Telegram.", privacy: "Telegram bot chats are not end-to-end encrypted.", connect: "Connect" },
  slack: { title: "Slack", about: "DM Magnus and send it files, @mention it in a thread, send it any message, and answer approvals in Slack.", privacy: "Your messages with Magnus are kept by Slack, in your company's workspace.", connect: "Link" },
  email_cc: { title: "Email", about: "Email or CC Magnus from your verified work address to run tasks and get approvals.", privacy: "Replies are emailed strictly to your authenticated address, never replied-all to external CCs.", connect: "Link" },
  msteams: { title: "Microsoft Teams", about: "DM Magnus or @mention it in Microsoft Teams and act on Adaptive Card approvals.", privacy: "Your messages stay inside your organization's Microsoft Teams tenant.", connect: "Link" },
  whatsapp: { title: "WhatsApp", about: "Message Magnus and approve or reject tasks directly from WhatsApp.", privacy: "Messages travel through Meta's WhatsApp Cloud API.", connect: "Connect" },
};

/** What a Slack row says before Magnus is in the workspace. */
const SLACK_NOT_ADDED = "Ask your admin to add Magnus to Slack.";

const Channels = {
  /** The channels this server offers, each with whether the person linked
   * it; Slack also while it waits for an admin to add it.
   * @returns {Promise<ChannelRow[]>} */
  async list() {
    const r = await Server.reach.list();
    return (r.channels || []).filter(c => c.available || c.linked || (c.id === "slack" && c.configured));
  },
  /** Link the channel: Telegram opens its one-time link; Slack links at
   * once by the person's email, else opens Magnus's DM in Slack, where
   * writing brings a link. WhatsApp displays a one-time LINK code.
   * @param {string} id @returns {Promise<boolean>} */
  async connect(id) {
    /** @type {{url?: string, linked?: boolean, instruction?: string}} */
    const r = await Server.reach.link(id);
    if (r.linked) return true;
    if (r.url) await Magnus.openExternal(r.url);
    if (r.instruction) toast(r.instruction);
    return false;
  },
  /** @param {string} id */
  unlink: id => Server.reach.unlink(id),
  /** A channel's name, for any screen that lists them. @param {string} id */
  title: id => CHANNEL_TEXT[id]?.title || id,
  /** What a person reads about a channel: its name, what it does, its
   * privacy line and its button. @param {string} id */
  text: id => CHANNEL_TEXT[id] || { title: id, about: "", privacy: "", connect: "Connect" },
  /** What a channel says while it waits for an admin to add Magnus. */
  notAdded: SLACK_NOT_ADDED,
  /** The card in Settings, drawn into `el`. Nothing shows while the server
   * offers no channel. @param {HTMLElement} el */
  async card(el) {
    let rows = [];
    try { rows = await Channels.list(); } catch { rows = []; }
    if (!rows.length) { el.innerHTML = ""; return; }
    paint(el, `<h3>Channels</h3><div class="card">${rows.map(c => {
      const t = Channels.text(c.id);
      const state = c.linked ? `Linked${c.account ? ` as ${esc(c.account)}` : ""}.` : c.available ? esc(t.about) : esc(SLACK_NOT_ADDED);
      const act = c.linked ? `<button type="button" class="small" data-channel-unlink="${esc(c.id)}">Unlink</button>`
        : c.available ? `<button type="button" class="small" data-channel-connect="${esc(c.id)}">${esc(t.connect)}</button>` : "";
      return `<div class="row" style="flex-wrap:wrap" data-channel-row="${esc(c.id)}"><span><span>${esc(t.title)}</span>
        <span class="small muted" style="display:block">${state}</span>
        <span class="small faint" style="display:block">${esc(t.privacy)}</span></span>${act}</div>`;
    }).join("")}</div>`);
    el.onclick = async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      const connect = /** @type {?HTMLElement} */ (t.closest("[data-channel-connect]"));
      const unlink = /** @type {?HTMLElement} */ (t.closest("[data-channel-unlink]"));
      try {
        if (connect) {
          const id = connect.dataset.channelConnect || "";
          if (await Channels.connect(id)) { toast("Linked."); await Channels.card(el); }
          else toast(id === "slack" ? "Write to Magnus in Slack: it sends you a link to finish." : `Finish linking in ${Channels.title(id)}, then come back here.`);
        } else if (unlink) { await Channels.unlink(unlink.dataset.channelUnlink || ""); toast("Unlinked."); await Channels.card(el); }
      } catch (err) { toast(err.message); }
    };
  },

  /** Admin › Connectors: Magnus's Slack app, with Add to Slack and the
   * addresses to give Slack. In Socket Mode Magnus connects to Slack itself
   * and needs no public address: the admin pastes the bot token instead.
   * Nothing shows while it is off.
   * @param {HTMLElement} el */
  async slackAdmin(el) {
    /** @type {?SlackAdmin} */
    let v = null;
    try { v = await Server.slack.status(); } catch { v = null; }
    if (!v || !v.enabled) { el.innerHTML = ""; return; }
    const missing = (v.socket ? [!v.app_token && "the app-level token (slack_app_token)"]
      : [!v.public && "a public address", !v.signing_secret && "the signing secret (slack_signing_secret)", !v.client_secret && "the Slack client secret"]).filter(Boolean);
    // The channels Magnus is in, for each workspace's report channel.
    const rooms = await Promise.all(v.workspaces.map(w => Server.slack.channels(w.id).then(
      (/** @type {{channels?: SlackRoom[]}} */ r) => ({ list: r.channels || [], error: "" }),
      (/** @type {any} */ err) => ({ list: /** @type {SlackRoom[]} */ ([]), error: err.body?.error || err.message || "" }))));
    const rows = v.workspaces.map((w, i) => `<div class="row" data-slack-workspace="${esc(w.id)}"><span>${esc(w.name)}
      <span class="small muted" style="display:block">Added by ${esc(w.by || "someone no longer here")}</span></span>
      <button type="button" class="small" data-slack-remove="${esc(w.id)}">Remove</button></div>
      ${Channels.reportPicker(w, rooms[i].list, rooms[i].error)}`).join("");
    const urls = v.urls && !v.socket ? `<p class="small muted">Slack posts to ${esc(v.urls.events)} (events) and ${esc(v.urls.interactivity)} (interactivity), and comes back to ${esc(v.urls.redirect)}.</p>` : "";
    paint(el, `<h2>Magnus in Slack</h2>
      <p class="small muted">People DM Magnus or @mention it in a thread; each request runs as the person who asked.</p>
      ${missing.length ? `<p class="small">Still needed: ${esc(missing.join(", "))}.</p>` : ""}
      ${rows ? `<div class="card">${rows}</div>` : ""}${urls}
      ${v.socket ? `<p class="small muted">Magnus connects to Slack itself (Socket Mode). Create your company's Magnus app at api.slack.com/apps from this manifest, install it to your workspace, then paste its Bot User OAuth Token here.</p>
      <button type="button" class="small" data-slack-manifest>Copy the app manifest</button>
      <div class="row"><input type="password" autocomplete="off" placeholder="xoxb-…" aria-label="Bot User OAuth Token" data-slack-token>
      <button type="button" data-slack-paste${missing.length ? " disabled" : ""}>Add workspace</button></div>`
      : `<button type="button" data-slack-add${missing.length ? " disabled" : ""}>Add to Slack</button>`}`);
    el.onclick = async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      const remove = /** @type {?HTMLElement} */ (t.closest("[data-slack-remove]"));
      try {
        if (t.closest("[data-slack-add]")) {
          const r = await Server.slack.install();
          await Magnus.openExternal(r.url);
          toast("Finish in Slack, then come back here.");
        } else if (t.closest("[data-slack-manifest]")) {
          const m = await Server.slack.manifest();
          await navigator.clipboard.writeText(JSON.stringify(m, null, 2));
          toast("Copied. In Slack, choose Create New App, then From a manifest.");
        } else if (t.closest("[data-slack-paste]")) {
          const input = /** @type {?HTMLInputElement} */ (el.querySelector("[data-slack-token]"));
          const token = (input?.value || "").trim();
          if (!token) { toast("Paste the Bot User OAuth Token first."); return; }
          await Server.slack.add(token);
          toast("Magnus is in that workspace now.");
          await Channels.slackAdmin(el);
        } else if (remove) {
          await Server.slack.remove(remove.dataset.slackRemove || "");
          toast("Magnus is out of that workspace.");
          await Channels.slackAdmin(el);
        }
      } catch (err) { if (!err.cancelled) toast(err.body?.error || err.message); }
    };
    el.onchange = async e => {
      const pick = /** @type {?HTMLSelectElement} */ (/** @type {HTMLElement} */ (e.target).closest("[data-slack-report]"));
      if (!pick) return;
      try {
        await Server.slack.report(pick.dataset.slackReport || "", pick.value || null);
        toast(pick.value ? "Reports go to that channel now." : "No report channel now.");
        await Channels.slackAdmin(el);
      } catch (err) { if (!err.cancelled) toast(err.body?.error || err.message); }
    };
  },

  /** A workspace's report channel: where people's routines post their
   * reports for everyone there, picked from the channels Magnus is in.
   * @param {SlackWorkspace} w @param {SlackRoom[]} list @param {string} error */
  reportPicker(w, list, error) {
    const rooms = w.report && !list.some(r => r.id === w.report?.id) ? [w.report, ...list] : list;
    const options = [`<option value="">None</option>`, ...rooms.map(r => `<option value="${esc(r.id)}"${w.report?.id === r.id ? " selected" : ""}>#${esc(r.name)}</option>`)].join("");
    const note = error ? esc(error) : list.length ? "Routines can post their reports here, for everyone in the channel." : "Invite @Magnus to a channel in Slack to pick it here.";
    return `<div class="row" data-slack-report-row="${esc(w.id)}"><label for="slack-report-${esc(w.id)}">Report channel</label>
      <select id="slack-report-${esc(w.id)}" data-slack-report="${esc(w.id)}">${options}</select></div>
      <p class="small muted">${note}</p>`;
  },
};

// The one-time link Magnus sent in Slack, opened in the app: it links the
// Slack account to the person signed in, then shows Settings.
route(/^#\/link\/slack\?code=([^&]+)$/, async (main, code) => {
  paint(main, `<p class="muted">Linking your Slack account…</p>`);
  try {
    await Server.reach.claim(decodeURIComponent(code));
    toast("Slack is linked to your Magnus account.");
  } catch (err) { toast(err.body?.error || err.message); }
  location.replace("#/settings");
});

route(/^#\/link\/msteams\?code=([^&]+)$/, async (main, code) => {
  paint(main, `<p class="muted">Linking your Microsoft Teams account…</p>`);
  try {
    await Server.reach.claimFor("msteams", decodeURIComponent(code));
    toast("Microsoft Teams is linked to your Magnus account.");
  } catch (err) { toast(err.body?.error || err.message); }
  location.replace("#/settings");
});

route(/^#\/link\/whatsapp\?code=([^&]+)$/, async (main, code) => {
  paint(main, `<p class="muted">Linking your WhatsApp account…</p>`);
  try {
    await Server.reach.claimFor("whatsapp", decodeURIComponent(code));
    toast("WhatsApp is linked to your Magnus account.");
  } catch (err) { toast(err.body?.error || err.message); }
  location.replace("#/settings");
});
