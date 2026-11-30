// Unified Shared Canvas adapter: surfaces Project Settings (people and shared
// apps), Search, and Activity (mentions and replies) natively in the single
// Canvas (#detail) when viewing a shared conversation. Files, Knowledge and
// Instructions live on Shared Project Home (#/shared/:ws).
"use strict";

const SharedCanvas = (() => {
  /**
   * Renders a shared project view (`settings`, `activity`, `search:<q>`) inside
   * the unified Canvas.
   * @param {string} [subId]
   */
  async function view(subId = "settings") {
    const sh = (typeof App !== "undefined" && App.shared) || (typeof Shared !== "undefined" && Shared.ws ? { ws: Shared.ws, channel: SharedChat.s?.channel || null, project: null, home: Shared.home } : null);
    if (!sh || !sh.ws) return { body: `<p class="empty">Open a shared conversation to view its workspace.</p>` };
    const ws = sh.ws, home = sh.home || Shared.home || await loadHome(ws);
    const colon = subId.indexOf(":");
    const kind = colon < 0 ? (subId || "settings") : subId.slice(0, colon);
    const arg = colon < 0 ? "" : subId.slice(colon + 1);
    const titles = { settings: "Project settings", activity: "Activity", search: arg ? `Search: ${arg}` : "Search" };
    const head = `<h2>${esc(titles[kind] || "Project settings")}</h2><p class="small muted">${esc(home.name)}</p>`;
    const nameOf = id => speakerName(home, id);
    const redraw = () => { if (typeof drawPanel === "function") drawPanel(); if (typeof NovaStage !== "undefined") NovaStage.refresh(); };

    if (kind === "search") {
      const found = arg.trim() ? await Server.workspaces.search(ws, arg).catch(() => ({})) : {};
      const items = typeof foundItems === "function" ? foundItems(found, home) : [];
      const body = `<form class="shared-search-form" data-shared-search><input value="${esc(arg)}" aria-label="Search shared project" placeholder="Search messages, files and knowledge"><button class="primary">Search</button></form>
        ${items.length ? `<ul class="shared-activity-list">${items.map((it, i) => `<li><button class="link" data-found="${i}"><strong>${esc(it.label)}</strong></button> <span class="small faint">${esc(it.hint || "")}</span></li>`).join("")}</ul>` : `<p class="empty">${arg ? "Nothing found." : "Type what to look for."}</p>`}`;
      return {
        head, body,
        after: el => {
          el.onsubmit = e => { if (e.target.matches("[data-shared-search]")) { e.preventDefault(); openPanel(`shared:search:${$("input", e.target).value.trim()}`); } };
          el.onclick = e => { const b = e.target.closest("[data-found]"); if (b && typeof SharedCommand !== "undefined") SharedCommand.run(items[Number(b.dataset.found)].run); };
        },
      };
    }

    if (kind === "activity") {
      const a = await Server.workspaces.activity(ws).catch(() => ({ mentions: [], replies: [] }));
      const row = i => `<li><a href="${sharedHref(ws, { kind: "channel", id: i.channel, thread: i.thread || undefined })}"><strong>${esc(nameOf(i.sender))}</strong> in ${esc(i.channel_name || "direct")} <span class="small faint">${esc(when(i.at))}</span><div class="small">${Compose.maskedText(firstLine(i.text))}</div></a></li>`;
      const section = (title, list, empty) => `<h3>${title}</h3>${list.length ? `<ul class="shared-activity-list">${list.map(row).join("")}</ul>` : `<p class="small faint">${empty}</p>`}`;
      return {
        head,
        body: `${section("Mentions", a.mentions || [], "No one has mentioned you.")}${section("Replies", a.replies || [], "No replies yet.")}`,
      };
    }

    const peer = canCollaborate(home);
    const [candidates, caps] = await Promise.all([
      peer ? Server.workspaces.people(ws).catch(() => []) : Promise.resolve([]),
      Server.workspaces.capabilities ? Server.workspaces.capabilities(ws).catch(() => []) : Promise.resolve([]),
    ]);
    const body = sharedPeopleHtml(home, candidates, caps, sharedAppsHtml(home));
    return {
      head, body,
      after: el => {
        const again = async () => { await loadHome(ws); redraw(); };
        wirePeopleSettings(el, ws, home, candidates, again);
        wireSharedApps(el, ws, home, again);
      },
    };
  }

  return { view };
})();

if (typeof PANEL_TITLES !== "undefined") PANEL_TITLES.shared = "Shared project";
if (typeof PANELS !== "undefined") PANELS.shared = id => SharedCanvas.view(id);
