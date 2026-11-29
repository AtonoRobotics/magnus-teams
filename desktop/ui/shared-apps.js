// A shared project's apps (the spec: an admin grants a shared connector,
// such as a shared mailbox or CRM, with rules per role). Someone
// who asks their own Magnus in the project and has no sign-in of their own
// to an app acts through the project's, when the app is open to their role
// and the project is signed in to it (2026-11-28-projects-without-hoops, 4).
// The project's admins choose; everyone else sees what is open to them.
"use strict";

/** The roles each choice opens an app to. A guest gets none. */
const SHARED_APP_ROLES = { off: [], members: ["member", "admin", "owner"], admins: ["admin", "owner"] };

/** @type {Array<[keyof typeof SHARED_APP_ROLES, string]>} */
const SHARED_APP_CHOICES = [["off", "Not here"], ["members", "Everyone but guests"], ["admins", "Admins only"]];

/** Which choice an app's roles are. @param {SharedApp} a @returns {keyof typeof SHARED_APP_ROLES} */
const sharedAppWho = a => !a.roles.length ? "off" : a.roles.includes("member") ? "members" : "admins";

/** The Apps card in Project Settings: every app for an admin, the open ones
 * for everyone else, and nothing when no app is open. @param {SharedHome} home */
function sharedAppsHtml(home) {
  const admin = isSharedAdmin(home);
  const apps = (home.apps || []).filter(a => admin || a.roles.length);
  if (!apps.length) return "";
  const row = (/** @type {SharedApp} */ a) => {
    const w = sharedAppWho(a);
    const label = SHARED_APP_CHOICES.find(([v]) => v === w)?.[1] || "";
    const pick = admin
      ? `<select data-app-roles aria-label="Who may have their Magnus use ${esc(a.title)} here">${SHARED_APP_CHOICES.map(([v, l]) => `<option value="${v}"${v === w ? " selected" : ""}>${l}</option>`).join("")}</select>`
      : `<span class="small muted">${esc(label)}</span>`;
    const sign = !a.signs_in || w === "off" ? "" : a.signed_in
      ? `<span class="small faint">Connected</span>${admin ? `<button type="button" class="link" data-app-disconnect>Disconnect</button>` : ""}`
      : admin ? `<button type="button" data-app-connect>Connect</button>` : `<span class="small faint">Not connected</span>`;
    return `<div class="gbox-row shared-app-row" data-app="${esc(a.name)}" data-title="${esc(a.title)}"><span class="gbox-main"><span class="gbox-lbl">${esc(a.title)}</span></span>${pick}${sign}</div>`;
  };
  const note = admin
    ? "When someone here has no sign-in of their own to an app, their Magnus uses the project's. Connect it with the account the project shares, not your own: everyone it is open to can have their Magnus act through it."
    : "When you have no sign-in of your own to one of these, your Magnus uses the project's.";
  return `<section class="companion-sec shared-apps" data-shared-apps><div class="companion-sec-head"><span>Apps</span></div>
    <p class="small faint">${esc(note)}</p>
    <div class="gbox">${apps.map(row).join("")}</div></section>`;
}

/** An admin signs an app in for the shared project, as a person connects
 * their own (app-library.js): the browser, then the sign-in caught here, or,
 * in a browser, back at the server's own address (connect-web.js).
 * @param {string} ws @param {SharedApp} a */
async function connectSharedApp(ws, a) {
  if (!Magnus.loopbackOpen) {
    const back = ConnectWeb.returnFor(a);
    if (!back) { toast(ConnectWeb.why(a, a.name)); return; }
    return ConnectWeb.go({ name: a.name, title: a.title, ws }, back, redirect => Server.workspaces.appSignIn(ws, a.name, redirect));
  }
  const caught = await Magnus.loopbackOpen(null);
  const r = await Server.workspaces.appSignIn(ws, a.name, caught);
  Magnus.openExternal(r.authorize_url).catch(() => {});
  const got = await Magnus.loopbackWait();
  if (got.state !== r.state) throw new Error("That sign-in came back for another request. Try again.");
  await Server.workspaces.appSignInComplete(ws, a.name, { state: got.state, code: got.code, iss: got.iss });
  toast(`${a.title} is connected for the shared project.`);
}

/**
 * Wires the Apps card once per host element; a redraw only updates what
 * the handlers read.
 * @param {HTMLElement} root @param {string} ws @param {SharedHome} home @param {() => Promise<void>} onReload
 */
function wireSharedApps(root, ws, home, onReload) {
  /** @type {any} */ (root)._appsCtx = { ws, home, onReload };
  if (root.dataset.appsBound) return;
  root.dataset.appsBound = "1";
  const app = (/** @type {any} */ e) => {
    const el = e.target.closest?.("[data-app]"), ctx = /** @type {any} */ (root)._appsCtx;
    return el && ctx ? { ctx, a: (ctx.home.apps || []).find((/** @type {SharedApp} */ x) => x.name === el.dataset.app) } : null;
  };
  root.addEventListener("change", async e => {
    if (!/** @type {any} */ (e.target).matches?.("[data-app-roles]")) return;
    const got = app(e);
    if (!got?.a) return;
    const choice = /** @type {keyof typeof SHARED_APP_ROLES} */ (/** @type {HTMLSelectElement} */ (e.target).value);
    try { await Server.workspaces.grantApp(got.ctx.ws, got.a.name, SHARED_APP_ROLES[choice] || []); toast("Changed."); } catch (err) { toast(/** @type {Error} */ (err).message); }
    await got.ctx.onReload();
  });
  root.addEventListener("click", async e => {
    const t = /** @type {any} */ (e.target);
    const connect = t.closest?.("[data-app-connect]"), disconnect = t.closest?.("[data-app-disconnect]");
    if (!connect && !disconnect) return;
    const got = app(e);
    if (!got?.a) return;
    const { ctx, a } = got;
    if (disconnect && !(await ask(`Disconnect ${a.title} from ${ctx.home.name}? Magnus stops using the project's sign-in at once. Everyone's own connections stay.`, "Disconnect"))) return;
    try {
      if (connect) await connectSharedApp(ctx.ws, a);
      else { await Server.workspaces.appDisconnect(ctx.ws, a.name); toast("Disconnected."); }
    } catch (err) { toast(/** @type {any} */ (err).body?.message || /** @type {Error} */ (err).message); }
    await ctx.onReload();
  });
}
