// Connecting an app grants its use (spec rev 140, "Permissions and tasks";
// decisions/2026-11-10-connect-consent.md). Connecting shows one screen:
// what Magnus can read in the app, what it can change and send, and the
// risks, in plain words. Accepting it lets Magnus use every tool the app
// offers; no tool is reviewed on its own, and no description is shown. A
// third-party server that later adds a tool that can change or send asks
// once, for the whole app, on one card: keep it, or disconnect.

/**
 * The connect screen as the server words it (GET /v1/connectors/{name}/terms).
 * @typedef {{ app: string, title: string, reads: string[], changes: string[], risks: string[], cannot: string|null, terms: string }} ConnectTerms
 */
/**
 * The per-app card's details: the app and its new tools that change or send.
 * @typedef {{ app: string, title: string, tools: { tool: string, risk: string, does: string }[] }} AppToolsDetails
 */

/** One part of the screen: a heading and its lines, or what it says when there are none. */
function connectPart(head, lines, none) {
  return `<h3>${esc(head)}</h3>${lines.length ? `<ul class="cp-list">${lines.map(l => `<li>${esc(l)}</li>`).join("")}</ul>` : `<p class="small muted">${esc(none)}</p>`}`;
}

/**
 * The screen itself: three parts and two buttons. Nothing per tool to tick.
 * @param {ConnectTerms} t
 */
function connectScreenHtml(t) {
  return `<div class="connect-screen" data-connect="${esc(t.app)}"><h2>Connect ${esc(t.title)}</h2>
    ${connectPart("What Magnus can read", t.reads || [], "Nothing to read.")}
    ${connectPart("What it can change and send", t.changes || [], "Nothing: it only reads.")}
    ${t.cannot ? `<p class="small">It cannot: ${esc(t.cannot)}.</p>` : ""}
    ${connectPart("The risks", t.risks || [], "None to speak of.")}
    <p class="small muted">Connecting lets Magnus use all of this when your requests need it. You can disconnect at any time.</p>
    <div class="row"><button data-connect-answer="no">Back</button><button class="primary" data-connect-answer="yes">Connect</button></div></div>`;
}

/**
 * Show the screen; true when the person accepts it.
 * @param {ConnectTerms} t
 * @returns {Promise<boolean>}
 */
function connectScreen(t) {
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask connect";
    d.innerHTML = connectScreenHtml(t);
    d.addEventListener("click", e => { const b = e.target.closest("[data-connect-answer]"); if (b) d.close(b.dataset.connectAnswer); });
    d.addEventListener("close", () => { d.remove(); done(d.returnValue === "yes"); });
    document.body.append(d);
    d.showModal();
    d.querySelector("[data-connect-answer=no]").focus();
  });
}

/**
 * Read the screen, show it, and record the consent. False: they went back.
 * @param {string} name
 */
async function consentToConnect(name) {
  /** @type {ConnectTerms} */
  const t = await Server.connectors.terms(name);
  if (!await connectScreen(t)) return false;
  await Server.connectors.consent(name, t.terms);
  return true;
}

/**
 * Combined connect screen for a suite of apps sharing one OAuth consent:
 * deduplicates reads/changes/risks and records consent for every app.
 * @param {string[]} names @param {string} title
 */
async function consentToConnectSuite(names, title) {
  /** @type {ConnectTerms[]} */
  const list = await Promise.all(names.map(n => Server.connectors.terms(n)));
  const uniq = arr => [...new Set(arr.filter(Boolean))];
  const combined = {
    app: names.join(","),
    title,
    reads: uniq(list.flatMap(t => t.reads || [])),
    changes: uniq(list.flatMap(t => t.changes || [])),
    risks: uniq(list.flatMap(t => t.risks || [])),
    cannot: uniq(list.map(t => t.cannot || "")).join("; ") || null,
    terms: list.map(t => t.terms).join("+"),
  };
  if (!await connectScreen(combined)) return false;
  await Promise.all(list.map((t, i) => Server.connectors.consent(names[i], t.terms)));
  return true;
}

/**
 * A per-store app's store, as the person typed it: the host under its
 * domain (`acme` or `acme.myshopify.com` → `acme.myshopify.com`), or null
 * when it is not one. The server checks it again.
 * @param {string} typed @param {string} domain
 * @returns {string|null}
 */
function storeHost(typed, domain) {
  let t = String(typed || "").trim().toLowerCase().replace(/^https:\/\//, "").replace(/\/$/, "");
  if (t.endsWith(`.${domain}`)) t = t.slice(0, -domain.length - 1);
  return /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(t) ? `${t}.${domain}` : null;
}

/** The question a per-store app asks first: which store. @param {string} title @param {string} domain */
function storeAskHtml(title, domain) {
  return `<form method="dialog" class="connect-screen" data-store-ask><h2>Connect ${esc(title)}</h2>
    <label>Your store's address <input name="store" autocomplete="off" spellcheck="false" autocapitalize="off" placeholder="your-store.${esc(domain)}" required></label>
    <p class="small muted">The name in your store's address at Shopify, your-store.${esc(domain)}. Magnus reaches that store alone.</p>
    <p class="small" data-store-wrong hidden>That is not a store's address: it ends .${esc(domain)}.</p>
    <div class="row"><button type="button" data-store-answer="no">Back</button><button class="primary" data-store-answer="yes">Next</button></div></form>`;
}

/**
 * Ask which store; its host, or null when the person went back.
 * @param {string} title @param {string} domain
 * @returns {Promise<string|null>}
 */
function askStore(title, domain) {
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask connect";
    d.innerHTML = storeAskHtml(title, domain);
    const input = /** @type {HTMLInputElement} */ (d.querySelector("input[name=store]"));
    let host = /** @type {string|null} */ (null);
    d.addEventListener("click", e => {
      const b = /** @type {HTMLElement} */ (e.target).closest("[data-store-answer]");
      if (!b) return;
      e.preventDefault();
      if (/** @type {HTMLElement} */ (b).dataset.storeAnswer === "no") { d.close(); return; }
      host = storeHost(input.value, domain);
      /** @type {HTMLElement} */ (d.querySelector("[data-store-wrong]")).hidden = !!host;
      if (host) d.close();
    });
    d.addEventListener("close", () => { d.remove(); done(host); });
    document.body.append(d);
    d.showModal();
    input.focus();
  });
}

/** Normalize an account slot name (`work`, `personal`, `eu-store`), or null if invalid. */
function normalizeAccountSlot(typed) {
  const s = String(typed || "").trim().toLowerCase();
  if (!s || s === "default" || s === "primary" || s.includes("__") || s.includes(":")) return null;
  return /^[a-z0-9][a-z0-9._-]{0,47}$/.test(s) ? s : null;
}

/** Ask for a short label (`work`, `personal`, `client-a`) when adding a second account on an app. */
function askAccountSlot(title) {
  return new Promise(done => {
    const d = document.createElement("dialog");
    d.className = "ask connect";
    d.innerHTML = `<form method="dialog" class="connect-screen" data-slot-ask><h2>Add another ${esc(title)} account</h2>
      <label>Account slot label <input name="slot" autocomplete="off" spellcheck="false" autocapitalize="off" placeholder="work, personal, client-a" required></label>
      <p class="small muted">Give this account a short label so routines and approvals clearly distinguish it from your primary account.</p>
      <p class="small" data-slot-wrong hidden>Use letters, digits, hyphens, dots or underscores (up to 48 characters, not "primary").</p>
      <div class="row"><button type="button" data-slot-answer="no">Back</button><button class="primary" data-slot-answer="yes">Next</button></div></form>`;
    const input = /** @type {HTMLInputElement} */ (d.querySelector("input[name=slot]"));
    let chosen = /** @type {string|null} */ (null);
    d.addEventListener("click", e => {
      const b = /** @type {HTMLElement} */ (e.target).closest("[data-slot-answer]");
      if (!b) return;
      e.preventDefault();
      if (b.dataset.slotAnswer === "no") { d.close(); return; }
      chosen = normalizeAccountSlot(input.value);
      /** @type {HTMLElement} */ (d.querySelector("[data-slot-wrong]")).hidden = !!chosen;
      if (chosen) d.close();
    });
    d.addEventListener("close", () => { d.remove(); done(chosen); });
    document.body.append(d);
    d.showModal();
    input.focus();
  });
}

/**
 * The one card for an app's new tools that change or send: what they do in
 * plain words, never their descriptions; keep them, or disconnect the app.
 * @param {{ id: string, can_respond: boolean, details: AppToolsDetails }} i
 */
function appToolsCard(i) {
  const d = i.details || /** @type {AppToolsDetails} */ ({ app: "", title: "", tools: [] });
  return `<ul class="cp-list" data-app-tools="${esc(d.app)}">${(d.tools || []).map(t => `<li>${esc(t.does || t.tool)}</li>`).join("")}</ul>
    <p class="small muted">Keeping lets Magnus use ${d.tools?.length === 1 ? "it" : "them"} as it uses the rest of ${esc(d.title || d.app)}. Disconnecting removes ${esc(d.title || d.app)} for everyone.</p>
    ${buttons(i, [["keep", "Keep it", "primary"], ["disconnect", `Disconnect ${d.title || d.app}`]])}`;
}
