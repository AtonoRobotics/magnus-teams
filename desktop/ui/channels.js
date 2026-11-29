// Channels: other places a person reaches their own Magnus (Telegram first).
// The Settings card shows each channel the server offers, with Connect or
// Unlink, and `Channels` is what the onboarding screen calls too.
"use strict";

/** @typedef {{id: string, available: boolean, linked: boolean, account?: string}} ChannelRow */

/** A channel's name and what the person reads about it before connecting. */
const CHANNEL_TEXT = {
  telegram: { title: "Telegram", about: "Write to Magnus, send voice notes and files, and answer approvals from Telegram.", privacy: "Telegram bot chats are not end-to-end encrypted." },
};

const Channels = {
  /** The channels this server offers, each with whether the person linked it.
   * @returns {Promise<ChannelRow[]>} */
  async list() {
    const r = await Server.channels.list();
    return (r.channels || []).filter(c => c.available);
  },
  /** Open the channel's one-time link, where the person finishes linking.
   * @param {string} id @returns {Promise<string>} the link opened */
  async connect(id) {
    const r = await Server.channels.link(id);
    await Magnus.openExternal(r.url);
    return r.url;
  },
  /** @param {string} id */
  unlink: id => Server.channels.unlink(id),
  /** A channel's name, for any screen that lists them. @param {string} id */
  title: id => CHANNEL_TEXT[id]?.title || id,
  /** The card in Settings, drawn into `el`. Nothing shows while the server
   * offers no channel. @param {HTMLElement} el */
  async card(el) {
    let rows = [];
    try { rows = await Channels.list(); } catch { rows = []; }
    if (!rows.length) { el.innerHTML = ""; return; }
    paint(el, `<h3>Channels</h3><div class="card">${rows.map(c => {
      const t = CHANNEL_TEXT[c.id] || { title: c.id, about: "", privacy: "" };
      const state = c.linked ? `Linked${c.account ? ` as ${esc(c.account)}` : ""}.` : esc(t.about);
      const act = c.linked ? `<button type="button" class="small" data-channel-unlink="${esc(c.id)}">Unlink</button>`
        : `<button type="button" class="small" data-channel-connect="${esc(c.id)}">Connect</button>`;
      return `<div class="row" style="flex-wrap:wrap" data-channel-row="${esc(c.id)}"><span><span>${esc(t.title)}</span>
        <span class="small muted" style="display:block">${state}</span>
        <span class="small faint" style="display:block">${esc(t.privacy)}</span></span>${act}</div>`;
    }).join("")}</div>`);
    el.onclick = async e => {
      const connect = e.target.closest("[data-channel-connect]");
      const unlink = e.target.closest("[data-channel-unlink]");
      try {
        if (connect) { await Channels.connect(connect.dataset.channelConnect); toast("Finish linking in Telegram, then come back here."); }
        else if (unlink) { await Channels.unlink(unlink.dataset.channelUnlink); toast("Unlinked."); await Channels.card(el); }
      } catch (err) { toast(err.message); }
    };
  },
};
