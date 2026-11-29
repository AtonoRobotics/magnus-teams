// Admin › People (spec rev 141): invite by email or link, set each person's
// role (owner, admin, member or guest), turn an account off, sign them out
// of every device, and remove them. Removing asks whether their shared
// projects and agents go to someone else or are deleted; their own data is
// deleted either way, and the last owner cannot be removed. Opening a
// person's data is recorded and they are told, which the page says before
// anything is opened.
"use strict";

/**
 * @typedef {{id: string, name: string, email: ?string, role: "owner"|"admin"|"member"|"guest", status: "invited"|"active"|"disabled", last_sign_in: ?string, sessions: number}} AdminPerson
 * @typedef {{id?: string, email?: ?string, invite_token?: ?string, link: ?string, emailed: boolean, email_error?: string, by_link?: boolean, role?: string}} AdminInvite
 */

const ADMIN_ROLES = [["owner", "Owner"], ["admin", "Admin"], ["member", "Member"], ["guest", "Guest: reads and chats only"]];

/** What the admin passes on after an invitation: the link, and whether it
 * went by email. @param {AdminInvite} r */
function peopleInvited(r) {
  if (!r.link) {
    const then = r.by_link ? "make the link again" : "send them a new link from their row";
    return `<div class="banner bad" data-people-invited><p>There is no link to give: this server has no public address set (public_url, or the mail settings' link base). Set it, then ${then}.</p></div>`;
  }
  const how = r.by_link ? `Whoever opens this link makes their own account${r.role ? ` as ${esc(r.role)}` : ""}, with their name, email address and password.`
    : r.emailed ? "We emailed them the link." : r.email_error ? `The email did not go out (${esc(r.email_error)}). Send them this link yourself.` : "Send them this link yourself.";
  return `<div class="banner" data-people-invited><p>${how} It works once.</p><p><input readonly class="mono" value="${esc(r.link)}" aria-label="Invitation link" data-people-link> <button type="button" data-people-copy>Copy</button></p></div>`;
}

/** @param {AdminPerson} p @param {boolean} owner whether the viewer is an owner */
function peopleRow(p, owner) {
  const roles = ADMIN_ROLES.filter(([r]) => owner || r !== "owner" || p.role === "owner");
  const lock = p.role === "owner" && !owner ? " disabled" : "";
  const state = { invited: "Invited", active: "Active", disabled: "Turned off" }[p.status] || p.status;
  return `<tr data-person="${esc(p.id)}">
    <td><strong>${esc(p.name)}</strong><div class="small muted">${esc(p.email || p.id)}</div></td>
    <td><select data-people-role aria-label="Role of ${esc(p.name)}"${lock}>${roles.map(([r, l]) => `<option value="${r}"${r === p.role ? " selected" : ""}>${esc(l)}</option>`).join("")}</select></td>
    <td><span class="chip${p.status === "disabled" ? " bad" : ""}">${esc(state)}</span><div class="small muted">${p.last_sign_in ? `Signed in ${esc(when(p.last_sign_in))}` : "Never signed in"} · ${p.sessions} device${p.sessions === 1 ? "" : "s"}</div></td>
    <td class="row">
      ${p.status === "invited" ? `<button data-people-act="resend">New link</button><button data-people-act="password">Set password</button><button data-people-act="cancel">Withdraw</button>` : ""}
      ${p.status === "active" ? `<button data-people-act="password"${lock}>Set password</button><button data-people-act="sign-out">Sign out everywhere</button><button data-people-act="disable">Turn off</button>` : ""}
      ${p.status === "disabled" ? `<button data-people-act="enable">Turn on</button>` : ""}
      <button class="danger" data-people-act="remove">Remove</button>
    </td></tr>`;
}

/** @param {AdminPerson[]} people @param {boolean} owner */
function peopleHtml(people, owner) {
  return `<h2>People</h2>
    <form class="row" data-people-invite>
      <input name="name" placeholder="Name" aria-label="Name">
      <input name="email" type="email" placeholder="Email address, or none for a link" aria-label="Email address, or none for a link">
      <select name="role" aria-label="Role">${ADMIN_ROLES.filter(([r]) => owner || r !== "owner").map(([r, l]) => `<option value="${r}"${r === "member" ? " selected" : ""}>${esc(l)}</option>`).join("")}</select>
      <label class="small"><input type="checkbox" name="send" checked> Email the link</label>
      <button class="primary">Invite</button><span class="small faint">With no email address, you get a link to send.</span>
    </form>
    <div data-people-note></div>
    <table class="t" data-people><thead><tr><th>Person</th><th>Role</th><th>Status</th><th></th></tr></thead>
      <tbody>${people.map(p => peopleRow(p, owner)).join("")}</tbody></table>
    <div data-people-detail></div>
    <section data-admin-testers></section>
    <section data-admin-workspaces></section>`;
}

/** The removal sheet: transfer to someone, or delete. Resolves to the body
 * to send, or null when cancelled.
 * @param {AdminPerson} p @param {AdminPerson[]} people */
function peopleRemoveSheet(p, people) {
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask";
    d.setAttribute("aria-label", `Remove ${p.name}`);
    const others = people.filter(x => x.id !== p.id && x.status === "active");
    d.innerHTML = `<form class="stack" data-people-remove>
      <h2>Remove ${esc(p.name)}</h2>
      <p class="small">Their own chats, tasks, files and memory are deleted, and their devices signed out. This cannot be undone.</p>
      <fieldset><legend>Their projects, routines and shared projects</legend>
        <label><input type="radio" name="projects" value="transfer" checked> Give them to <select name="to" aria-label="Who receives them">${others.map(x => `<option value="${esc(x.id)}">${esc(x.name)}</option>`).join("")}</select></label>
        <p class="small muted">In a shared project the person you choose is not in, their projects and routines there go to its highest-ranked remaining member. A shared project with no other members is removed.</p>
        <label><input type="radio" name="projects" value="delete"> Delete them</label>
      </fieldset>
      <div class="row"><button type="button" data-cancel>Cancel</button><button class="danger" type="submit">Remove</button></div></form>`;
    let out = null;
    $("[data-cancel]", d).onclick = () => d.close();
    $("form", d).onsubmit = e => {
      e.preventDefault();
      const f = Object.fromEntries(new FormData(/** @type {HTMLFormElement} */ (e.target)));
      out = { projects: f.projects, to: f.to || null };
      d.close();
    };
    d.addEventListener("close", () => { d.remove(); done(out); });
    document.body.append(d);
    d.showModal();
  });
}

/** The Set password sheet: a one-time password, which the admin passes on.
 * Resolves to it, or null when cancelled.
 * @param {AdminPerson} p */
function peoplePasswordSheet(p) {
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask";
    d.setAttribute("aria-label", `Set a password for ${p.name}`);
    d.innerHTML = `<form class="stack" data-people-password>
      <h2>Set a password for ${esc(p.name)}</h2>
      <p class="small">Give it to them yourself. They sign in once with it and their email address or username, ${esc(p.id)}, then choose their own.${p.status === "active"
        ? " Their current password stops working now, they are signed out of every device, and we email them that it was reset. If they use an authenticator app, they still need its code."
        : " Their invitation link keeps working."}</p>
      <label>Password<input name="password" type="password" autocomplete="new-password" required></label>
      <label>Repeat it<input name="confirm" type="password" autocomplete="new-password" required></label>
      <p class="small" data-people-password-error role="alert" hidden></p>
      <div class="row"><button type="button" data-cancel>Cancel</button><button class="primary" type="submit">Set password</button></div></form>`;
    let out = null;
    $("[data-cancel]", d).onclick = () => d.close();
    $("form", d).onsubmit = e => {
      e.preventDefault();
      const f = Object.fromEntries(new FormData(/** @type {HTMLFormElement} */ (e.target)));
      if (f.password !== f.confirm) {
        const err = /** @type {HTMLElement} */ ($("[data-people-password-error]", d));
        err.textContent = "The two passwords do not match.";
        err.hidden = false;
        return;
      }
      out = String(f.password);
      d.close();
    };
    d.addEventListener("close", () => { d.remove(); done(out); });
    document.body.append(d);
    d.showModal();
  });
}

registerAdminSection("people", async el => {
  /** @type {{people: AdminPerson[]}} */
  const v = await Server.admin.people();
  const owner = !!AdminState.standing?.owner;
  const people = v.people || [];
  paint(el, peopleHtml(people, owner));
  // Its Workspaces part (admin-workspaces.js) draws itself under the people.
  if (typeof adminWorkspaces === "function") adminWorkspaces($("[data-admin-workspaces]", el));
  // Who is a tester (admin-testers.js).
  if (typeof adminTesters === "function") adminTesters($("[data-admin-testers]", el), people).catch(() => {});
  const note = $("[data-people-note]", el);
  const again = () => AdminState.sections.get("people")?.(el);
  /** @param {any} err */
  const failed = err => { if (!err.cancelled) toast(err.body?.message || err.message); };
  $("[data-people-invite]", el).onsubmit = async e => {
    e.preventDefault();
    const form = /** @type {HTMLFormElement} */ (e.target), f = Object.fromEntries(new FormData(form));
    try {
      const r = await Server.admin.addPerson({ name: f.name, email: f.email, role: f.role, send: f.send === "on" });
      await again();
      paint($("[data-people-note]", el), peopleInvited(r));
    } catch (err) { failed(err); }
  };
  el.onchange = async e => {
    const s = /** @type {HTMLSelectElement} */ (e.target);
    if (!s.matches("[data-people-role]")) return;
    const id = s.closest("[data-person]")?.getAttribute("data-person");
    try { await Server.admin.setRole(id, s.value); toast("Role changed."); }
    catch (err) { failed(err); }
    await again();
  };
  el.onclick = async e => {
    const t = /** @type {HTMLElement} */ (e.target);
    if (t.matches("[data-people-copy]")) { navigator.clipboard?.writeText($("[data-people-link]", el)?.value || ""); toast("Copied."); return; }
    const b = t.closest("[data-people-act]");
    if (!b) return;
    const id = b.closest("[data-person]")?.getAttribute("data-person");
    const p = people.find(x => x.id === id);
    if (!p) return;
    try {
      switch (b.dataset.peopleAct) {
        case "resend": paint(note, peopleInvited(await Server.admin.resendInvite(id))); return;
        case "password": {
          const pw = await peoplePasswordSheet(p);
          if (!pw) return;
          await Server.admin.setOneTimePassword(id, pw);
          toast(`Password set. ${p.name} signs in with it once, then chooses their own.${p.status === "active" ? " They are signed out everywhere." : ""}`);
          break;
        }
        case "cancel": await Server.admin.cancelInvite(id); toast("Invitation withdrawn."); break;
        case "sign-out": { const r = await Server.admin.signOut(id); toast(`Signed out of ${r.ended ?? 0} device${r.ended === 1 ? "" : "s"}.`); break; }
        case "disable": if (!await ask(`Turn off ${p.name}? They are signed out everywhere and their schedules pause.`, "Turn off", true)) return; await Server.admin.disable(id); toast(`${p.name} is turned off.`); break;
        case "enable": await Server.admin.enable(id); toast(`${p.name} is turned on.`); break;
        case "remove": {
          const body = await peopleRemoveSheet(p, people);
          if (!body) return;
          await Server.admin.removePerson(id, body);
          toast(`${p.name} is removed.`);
          break;
        }
        default: return;
      }
    } catch (err) { failed(err); }
    await again();
  };
});
