// Pure peer collaboration settings: any collaborator can add people on the
// server (1-click chips or typing a name) or invite by email / copy an invite
// link. One merged roster shows each collaborator with their advertised
// personal apps: no shared agent and no shared spend. The project's own
// apps are shared-apps.js's card, drawn between the roster and the Danger
// Zone. Its owner, the one who shared it, removes people and deletes it;
// anyone leaves from the Danger Zone at the bottom, and an owner leaving
// first picks who owns it after them (the owner, 2026-11-29: "Owner can
// assign project owner to another user if they leave it").
"use strict";

/** Whether the viewer owns the shared project. @param {SharedHome} home */
const isSharedOwner = home => home.role === "owner";

/** Who an owner leaving may hand the project to: its other members, not
 * its guests. @param {SharedHome} home */
const sharedHeirs = home => home.members.filter(m => m.id !== home.me && m.role === "member");

/** Whether the viewer is a peer collaborator (any non-guest member). @param {SharedHome} home */
const canCollaborate = home => home.role !== "guest";

/** Each shared project's last invite outcome. It carries the link a person
 * may have to send themselves, so it is drawn with the panel: the panel is
 * redrawn after an invite and on every refresh, and a note written into the
 * page alone was wiped before it could be read. @type {Map<string, string>} */
const inviteNotes = new Map();

/** What adding someone did: they were added, or, in a chat its owner shared
 * on its own, its owner was asked. @param {?{asked?: string}} r @param {string} name */
const added = (r, name) => r?.asked ? `Asked ${r.asked} to add ${name}: it is their chat.` : `Added ${name}.`;

/**
 * Pure peer Project Settings: two clean cards — People (unified add/invite +
 * 1-click suggestion chips + merged peer roster with advertised personal apps)
 * and Danger Zone at the bottom.
 * @param {SharedHome} home
 * @param {{ id: string, name: string }[]} candidates
 * @param {Array<{ id: string, name?: string, avatar?: any, apps?: Array<{ name: string, title?: string }> }>} [caps]
 * @param {string} [between] what is drawn between the roster and the Danger Zone
 */
function sharedPeopleHtml(home, candidates, caps = [], between = "") {
  const owner = isSharedOwner(home), peer = canCollaborate(home);
  const owners = home.members.filter(m => m.role === "owner").length;
  const candList = Array.isArray(candidates) ? candidates : [];
  const capById = new Map((Array.isArray(caps) ? caps : []).map(c => [c.id, c]));
  const lastOwner = home.role === "owner" && owners <= 1;

  const chips = candList.slice(0, 8).map(p =>
    `<button type="button" class="people-chip" data-quick-add="${esc(p.id)}" data-quick-name="${esc(p.name)}" title="Add ${esc(p.name)} to ${esc(home.name)}">+ ${esc(p.name)}</button>`
  ).join("");

  const addBlock = peer ? `<div class="people-add-wrap" data-people-add>
    <form class="people-add-form" data-people-invite>
      <input type="text" data-people-input placeholder="Name or email…" aria-label="Add collaborator by name or email" autocomplete="off">
      <button type="submit" class="primary">Add</button>
    </form>
    ${candList.length ? `<div class="people-chips" data-people-suggestions>${chips}</div>` : ""}
    <p class="small faint people-status" data-invite-result aria-live="polite">${esc(inviteNotes.get(home.id) || "")}</p>
  </div>` : "";

  const row = m => {
    const me = m.id === home.me;
    const cap = capById.get(m.id);
    const appNames = (cap?.apps || []).map(a => a.title || a.name).filter(Boolean);
    const sub = appNames.length ? appNames.join(" · ") : "Personal Magnus";
    const badge = m.role === "owner" ? `<span class="chip">Owner</span>` : m.role === "guest" ? `<span class="chip">Guest</span>` : "";
    const canRemove = owner && !me && m.role !== "owner";
    const action = canRemove ? `<button type="button" class="link" data-remove>Remove</button>` : "";
    return `<div class="gbox-row people-row" data-member="${esc(m.id)}" data-name="${esc(m.name)}">
      <span class="shared-face${m.online ? " on" : ""}">${avatar(m.name, false, m.id)}</span>
      <span class="gbox-main"><span class="gbox-lbl">${esc(m.name)}${me ? " (you)" : ""} ${badge}</span><span class="small muted">${esc(sub)}</span></span>
      ${action}
    </div>`;
  };

  const handOn = lastOwner && sharedHeirs(home).length > 0;
  const leaveBtn = !lastOwner
    ? `<div class="gbox-row people-danger-row"><span class="gbox-main"><span class="gbox-lbl">Leave ${esc(home.name)}</span></span><button type="button" data-leave>Leave</button></div>`
    : handOn
      ? `<div class="gbox-row people-danger-row"><span class="gbox-main"><span class="gbox-lbl">Leave ${esc(home.name)}</span><span class="small muted">You choose who owns it after you.</span></span><button type="button" data-hand-on>Leave</button></div>`
      : "";
  const deleteBtn = owner
    ? `<div class="gbox-row people-danger-row"><span class="gbox-main"><span class="gbox-lbl">Delete ${esc(home.name)}</span></span><button type="button" class="danger" data-delete-workspace>Delete project</button></div>`
    : "";
  const dangerSec = (leaveBtn || deleteBtn)
    ? `<section class="companion-sec people-danger"><div class="companion-sec-head"><span>Danger zone</span></div><div class="gbox">${leaveBtn}${deleteBtn}</div></section>`
    : "";

  return `<section class="companion-sec people-card">
    <div class="companion-sec-head people-head"><span>People <span class="count">${home.members.length}</span></span>${peer ? `<button type="button" class="link" data-invite-link>Copy invite link</button>` : ""}</div>
    ${addBlock}
    <div class="gbox people-roster" data-peer-roster>${home.members.map(row).join("")}</div>
  </section>${between}${dangerSec}`;
}

/**
 * Wires the unified Project Settings UI (live candidate filtering, 1-click chip
 * add, name/email(s) submit, 1-click Copy invite link, Remove, Leave, Delete)
 * once per host element so repeated redraws never double-fire requests.
 * @param {HTMLElement} root @param {string} ws @param {SharedHome} home
 * @param {{ id: string, name: string }[]} candidates @param {() => Promise<void>} onReload
 */
function wirePeopleSettings(root, ws, home, candidates, onReload) {
  root._peopleCtx = { ws, home, candidates: candidates || [], onReload };
  const input = /** @type {?HTMLInputElement} */ ($("[data-people-input]", root));
  if (input && typeof document !== "undefined" && document.activeElement !== input) {
    input.focus({ preventScroll: true });
  }
  if (root.dataset.peopleBound) return;
  root.dataset.peopleBound = "1";

  const renderChips = q => {
    const box = $("[data-people-suggestions]", root);
    const ctx = root._peopleCtx;
    if (!box || !ctx) return;
    const low = String(q || "").trim().toLowerCase();
    const list = (ctx.candidates || []).filter(p => !low || p.name.toLowerCase().includes(low) || p.id.toLowerCase().includes(low)).slice(0, 8);
    paint(box, list.map(p => `<button type="button" class="people-chip" data-quick-add="${esc(p.id)}" data-quick-name="${esc(p.name)}" title="Add ${esc(p.name)} to ${esc(ctx.home.name)}">+ ${esc(p.name)}</button>`).join(""));
  };

  root.addEventListener("input", e => {
    if (e.target.matches?.("[data-people-input]")) renderChips(e.target.value);
  });

  root.addEventListener("submit", async e => {
    const form = e.target.closest?.("[data-people-invite]");
    if (!form) return;
    e.preventDefault();
    const ctx = root._peopleCtx;
    if (!ctx) return;
    const field = $("[data-people-input]", form);
    const resultEl = $("[data-invite-result]", root);
    const raw = (field?.value || "").trim();
    if (!raw) return;
    const parts = raw.split(/[\s,;]+/).map(s => s.trim()).filter(Boolean);
    const emails = parts.filter(p => p.includes("@"));
    try {
      if (emails.length) {
        const notes = [];
        for (const email of emails) {
          const r = await Server.workspaces.invite(ctx.ws, email);
          notes.push(inviteOutcome(email, r));
        }
        if (field) field.value = "";
        inviteNotes.set(ctx.ws, notes.join(" "));
        await ctx.onReload();
        const afterRes = $("[data-invite-result]", root);
        if (afterRes) afterRes.textContent = notes.join(" ");
        else if (resultEl) resultEl.textContent = notes.join(" ");
        return;
      }
      const low = raw.toLowerCase();
      const match = (ctx.candidates || []).find(p => p.id.toLowerCase() === low || p.name.toLowerCase() === low)
        || (ctx.candidates || []).find(p => p.name.toLowerCase().startsWith(low));
      if (match) {
        toast(added(await Server.workspaces.setMember(ctx.ws, match.id, "member"), match.name));
        if (field) field.value = "";
        await ctx.onReload();
      } else {
        toast("Pick a teammate below or enter an email address to invite them.");
      }
    } catch (err) {
      toast(err.message);
    }
  });

  root.addEventListener("click", async e => {
    const ctx = root._peopleCtx;
    if (!ctx) return;
    const chip = e.target.closest?.("[data-quick-add]");
    if (chip) {
      const id = chip.dataset.quickAdd, name = chip.dataset.quickName || id;
      try {
        toast(added(await Server.workspaces.setMember(ctx.ws, id, "member"), name));
        await ctx.onReload();
      } catch (err) { toast(err.message); }
      return;
    }
    if (e.target.closest?.("[data-invite-link]")) {
      try {
        const r = await Server.workspaces.invite(ctx.ws);
        const link = serverLink(r);
        try { await navigator.clipboard.writeText(link); toast("Invite link copied. It works for a week."); } catch { /* clipboard unavailable */ }
        inviteNotes.set(ctx.ws, `Invite link (valid 7 days): ${link}`);
        const res = $("[data-invite-result]", root);
        if (res) res.textContent = inviteNotes.get(ctx.ws) || "";
      } catch (err) { toast(err.message); }
      return;
    }
    if (e.target.closest?.("[data-remove]")) {
      const m = e.target.closest("[data-member]");
      if (!m || !(await ask(`Remove ${m.dataset.name} from ${ctx.home.name}? They lose access at once. What they shared stays.`, "Remove"))) return;
      try { await Server.workspaces.removeMember(ctx.ws, m.dataset.member); await ctx.onReload(); } catch (err) { toast(err.message); }
      return;
    }
    if (e.target.closest?.("[data-leave]")) {
      if (!(await ask(`Leave ${ctx.home.name}? You lose access to its chats and files.`, "Leave"))) return;
      try { await Server.workspaces.removeMember(ctx.ws, ctx.home.me); leftWorkspaceQuietly(ctx.ws); toast(`You left ${ctx.home.name}.`); } catch (err) { toast(err.message); }
      return;
    }
    if (e.target.closest?.("[data-hand-on]")) {
      const heir = await askHeir(ctx.home);
      if (!heir) return;
      try {
        await Server.workspaces.setMember(ctx.ws, heir.id, "owner");
        await Server.workspaces.removeMember(ctx.ws, ctx.home.me);
        leftWorkspaceQuietly(ctx.ws);
        toast(`You left ${ctx.home.name}. ${heir.name} owns it now.`);
      } catch (err) { toast(err.message); }
      return;
    }
    if (e.target.closest?.("[data-delete-workspace]")) {
      await Projects.deleteShared(ctx.ws, ctx.home.name);
    }
  });
}

/** Forget a shared project the person is no longer in, and return to the list. */
function leftWorkspaceQuietly(ws) {
  delete Shared.homes[ws];
  if (Shared.ws === ws) { Shared.ws = null; Shared.home = null; }
  location.hash = "#/projects";
}

/** The owner leaving picks who owns the project after them, among its
 * members. Resolves the one picked, or null when they stay.
 * @param {SharedHome} home @returns {Promise<?{ id: string, name: string }>} */
function askHeir(home) {
  const heirs = sharedHeirs(home);
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask"; d.setAttribute("aria-label", `Leave ${home.name}`);
    d.innerHTML = `<p>${esc(`Who owns ${home.name} after you? They can remove people, choose its apps and delete it. You lose access to its chats and files.`)}</p>
      <label class="stack small">New owner<select data-heir>${heirs.map(m => `<option value="${esc(m.id)}">${esc(m.name)}</option>`).join("")}</select></label>
      <div class="row"><button data-ask="no">Cancel</button><button class="danger" data-ask="yes">Hand on and leave</button></div>`;
    const pick = /** @type {HTMLSelectElement} */ ($("[data-heir]", d));
    d.addEventListener("click", e => { const b = e.target.closest("[data-ask]"); if (b) d.close(b.dataset.ask); });
    d.addEventListener("close", () => { d.remove(); done(d.returnValue === "yes" ? heirs.find(m => m.id === pick.value) || null : null); });
    document.body.append(d);
    d.showModal();
    pick.focus();
  });
}

/** A confirmation for what cannot be undone: the button works once
 * `expected` is typed. Resolves whether the person went ahead. */
function askTyped(text, expected, label) {
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask"; d.setAttribute("aria-label", label);
    d.innerHTML = `<p>${esc(text)}</p><label class="stack small">Type “${esc(expected)}” to confirm<input data-typed autocomplete="off" spellcheck="false"></label>
      <div class="row"><button data-ask="no">Cancel</button><button class="danger" data-ask="yes" disabled>${esc(label)}</button></div>`;
    const input = /** @type {HTMLInputElement} */ ($("[data-typed]", d)), go = /** @type {HTMLButtonElement} */ ($("[data-ask=yes]", d));
    const ready = () => input.value.trim() === expected.trim();
    input.addEventListener("input", () => { go.disabled = !ready(); });
    input.addEventListener("keydown", e => { if (e.key === "Enter" && ready()) d.close("yes"); });
    d.addEventListener("click", e => { const b = e.target.closest("[data-ask]"); if (b && !b.disabled) d.close(b.dataset.ask); });
    d.addEventListener("close", () => { d.remove(); done(d.returnValue === "yes"); });
    document.body.append(d);
    d.showModal();
    input.focus();
  });
}
