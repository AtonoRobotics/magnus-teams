// The onboarding flow (decisions/2026-11-28-onboarding-in-magnus.md,
// 2026-11-29-onboarding-gathers-context.md): screens in a full window, shown
// once to a newcomer and reopened from Settings › Account. Connect your
// work, About you, Your company (an admin or owner, while the company
// context is empty), Reach Magnus anywhere, How you work and Let Magnus get
// to work. Each saves through what the app already uses: the connect flow
// (app-library.js), the context screens' stores (onboarding-context.js),
// Channels, and the card's own answers for Magnus's ideas (app-inbox.js
// respond). Finishing lands in the welcome conversation (welcome.js).
"use strict";

UI.back = '<path d="m15 6-6 6 6 6"/>';
UI.phone = '<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/>';

/** Start a conversation with `text` sent, or the new chat with it written in. @param {string} text */
async function startChatWith(text) {
  try {
    const res = await Server.chat.send({ text });
    if (res?.thread) { location.hash = `#/chat/${enc(res.thread)}`; return; }
  } catch { /* the box gets it instead */ }
  App.appSearch = text;
  location.hash = "#/chat/new";
}

const Onboarding = (() => {
  /** The work accounts the first screen connects, in its order. */
  const ACCOUNTS = [
    { name: "google-gmail", label: "Work Gmail", sub: "Your Google mail" },
    { name: "google-calendar", label: "Google Calendar", sub: "Your Google calendar" },
    { name: "microsoft-outlook", label: "Work Outlook", sub: "Your Microsoft mail" },
    { name: "microsoft-calendar", label: "Outlook Calendar", sub: "Your Microsoft calendar" },
  ];
  /** The work apps the first screen offers after them: Magnus reads each one connected to learn the work. */
  const WORK_APPS = [
    { name: "asana", label: "Asana", sub: "Your tasks and projects" },
    { name: "shopify", label: "Shopify", sub: "Your store, products and sales" },
    { name: "slack", label: "Slack", sub: "Your messages and channels" },
    { name: "github", label: "GitHub", sub: "Your code and issues" },
    { name: "linear", label: "Linear", sub: "Your issues and projects" },
    { name: "notion", label: "Notion", sub: "Your pages and notes" },
    { name: "google-drive", label: "Google Drive", sub: "Your documents" },
    { name: "microsoft-onedrive", label: "OneDrive", sub: "Your documents" },
  ];
  /** The screens: the headline on the left, and what it is for. */
  const STEPS = [
    { key: "accounts", title: "Connect your work.", sub: "Magnus works in your own mail, calendar and work apps: it reads what is waiting, drafts your replies and keeps your meetings straight." },
    { key: "about", title: "About you.", sub: "Magnus does better work when it knows what you do, what matters now and who you work with. Keep what it found, or say it in your own words." },
    { key: "company", title: "Your company.", sub: "What the company does, who it works with and who handles what, so Magnus fits the work of everyone here." },
    { key: "reach", title: "Reach Magnus anywhere.", sub: "Answer what Magnus asks from your phone, or talk to it in the apps you already use." },
    { key: "work", title: "How you work.", sub: "Magnus works around your day: what needs you arrives in your working hours, dates follow your time zone, and meetings are booked the way you like." },
    { key: "magnus", title: "Let Magnus get to work.", sub: "What Magnus could take over, from what it saw in your apps. Start one now, or find them later in Explore." },
  ];
  /** The screens whose answers are context for Magnus (onboarding-context.js). */
  const CONTEXT = ["about", "company", "work"];
  const PRIVACY = "Magnus reads your mail where it is kept. It doesn't copy your mailbox, and nothing you connect trains a model.";
  const IDEAS_WAIT = "Magnus is looking at your apps. Its ideas will appear here and in Explore.";
  const FIND_PROMPT = "Look at my last few weeks of mail and calendar and suggest three things you could take over for me, each with the evidence.";

  const state = { step: 0, connectors: /** @type {any[]} */ ([]), channels: /** @type {any[]} */ ([]), drawn: "", company: false };

  /** The screens this person sees: Your company only for an admin or owner while it is empty. */
  const steps = () => STEPS.filter(s => s.key !== "company" || state.company);
  const key = () => steps()[state.step].key;
  /** The context screen on view, if one is. */
  const context = () => /** @type {?("about"|"company"|"work")} */ (CONTEXT.includes(key()) ? key() : null);

  /** A newcomer: no tasks yet, and no conversation but Magnus's own openers. */
  const newcomer = () => !(App.tasks || []).length && (App.threads || []).every((/** @type {any} */ t) => t.opener);

  const connectors = () => (Array.isArray(App.connectors) ? App.connectors : state.connectors).filter((/** @type {any} */ c) => c.for_you !== false);

  /** The listed accounts this server offers the person, with the connector each is. @param {typeof ACCOUNTS} list */
  const offered = list => list.map(a => ({ ...a, c: connectors().find((/** @type {any} */ c) => c.name === a.name) })).filter(a => a.c);
  /** The mail and calendar accounts, then the work apps. */
  const accounts = () => offered(ACCOUNTS);
  const workApps = () => offered(WORK_APPS);

  /**
   * The channels the server offers (`Channels.list`), each with what the
   * person reads about it. None while the app has no Channels or the server
   * has no channels: no row is drawn for them.
   * @returns {Promise<Array<{ name: string, title: string, summary: string, privacy: string, connect: string, available: boolean, linked: boolean, account: string }>>}
   */
  async function channels() {
    if (typeof Channels === "undefined") return [];
    try {
      return (await Channels.list()).map(c => {
        const t = Channels.text(c.id);
        return { name: c.id, title: t.title, summary: t.about, privacy: t.privacy, connect: t.connect,
          available: !!c.available, linked: !!c.linked, account: c.account || "" };
      });
    } catch { return []; }
  }

  /** A channel row's right side: Connected, its button, or what it waits for. @param {Awaited<ReturnType<typeof channels>>[number]} ch */
  function reachState(ch) {
    if (ch.linked) return `<span class="onb-ok">${icon("done")}Connected${ch.account ? ` as ${esc(ch.account)}` : ""}</span>`;
    if (!ch.available) return `<span class="small muted">${esc(Channels.notAdded)}</span>`;
    return `<button type="button" class="primary" data-reach-connect="${esc(ch.name)}" aria-label="${esc(ch.connect)} ${esc(ch.title)}">${esc(ch.connect)}</button>`;
  }

  /** The ways to reach Magnus: phone approvals, then each channel. @param {Awaited<ReturnType<typeof channels>>} list */
  function reachHtml(list) {
    const url = MobileApprove.approveUrl();
    const phone = url
      ? `<li class="onb-row"><span class="onb-ico">${icon("phone")}</span><div class="onb-row-text"><strong>Approve from your phone</strong>
      <span class="small muted">Open this link on your phone to answer what Magnus asks, wherever you are.</span><code class="onb-link">${esc(url)}</code></div>
      <button type="button" data-reach-copy>Copy link</button></li>`
      : `<li class="onb-row"><span class="onb-ico">${icon("phone")}</span><div class="onb-row-text"><strong>Approve from your phone</strong>
      <span class="small muted">${esc(MobileApprove.NO_PUBLIC)}</span></div></li>`;
    const rows = list.map(ch => `<li class="onb-row" data-channel="${esc(ch.name)}"><span class="onb-ico">${icon("chat")}</span><div class="onb-row-text"><strong>${esc(ch.title)}</strong>
      <span class="small muted">${esc(ch.summary || `Talk to Magnus and answer what it asks in ${ch.title}.`)}</span>${ch.privacy ? `<span class="small muted">${esc(ch.privacy)}</span>` : ""}</div>
      ${reachState(ch)}</li>`).join("");
    return `<ul class="onb-list">${phone}${rows}</ul>`;
  }

  /** A click on a reach row, wherever it is drawn; true when it was one. @param {Event} e @param {() => Promise<void>} after */
  async function reachClick(e, after) {
    const t = /** @type {HTMLElement} */ (e.target);
    if (t.closest("[data-reach-copy]")) {
      const url = MobileApprove.approveUrl();
      if (!url) { toast(MobileApprove.NO_PUBLIC); return true; }
      try { await copyText(url); toast("Link copied. Open it on your phone."); } catch { toast(url); }
      return true;
    }
    const b = /** @type {?HTMLButtonElement} */ (t.closest("[data-reach-connect]"));
    if (!b || typeof Channels === "undefined") return false;
    b.disabled = true;
    try { await Channels.connect(b.dataset.reachConnect); } catch (err) { toast(/** @type {Error} */ (err).message || String(err)); }
    await after();
    return true;
  }

  /**
   * Whether an idea keeps running rather than being one task. A welcome card
   * says so in `group` (where `schedule` already means the schedule it made);
   * an idea in For you says so by its timing. @param {any} d an idea's details or a card
   */
  const keeps = d => (d?.group ? d.group === "keep_running" : !!(d?.every_minutes || d?.daily_at || d?.schedule));

  /** One-consent suites offered when two or more of their brokered apps are available. */
  const SUITES = [
    { id: "google", label: "Google Workspace", apps: ["google-gmail", "google-calendar", "google-drive"] },
    { id: "microsoft", label: "Microsoft 365", apps: ["microsoft-outlook", "microsoft-calendar", "microsoft-onedrive"] },
  ];

  function suiteRows() {
    const all = [...accounts(), ...workApps()];
    return SUITES.map(s => {
      const eligible = all.filter(a => s.apps.includes(a.c.name) && (a.c.suite_eligible ?? a.c.name !== "google-drive"));
      const pending = eligible.filter(a => stateOf(a.c) !== "connected");
      if (pending.length < 2) return "";
      const names = pending.map(a => a.c.name).join(",");
      const labels = pending.map(a => a.label).join(", ");
      const busy = pending.some(a => stateOf(a.c) === "connecting");
      const btn = busy
        ? `<button type="button" data-act="connect-page" data-url="${esc(Connecting[pending[0].c.name] || "")}">Finish sign-in</button>`
        : `<button type="button" class="primary" data-act="connect-suite" data-suite="${esc(s.id)}" data-suite-title="${esc(s.label)}" data-apps="${esc(names)}">Connect suite</button>`;
      return `<li class="onb-row" data-suite-row="${esc(s.id)}">${tile(pending[0].c)}<div class="onb-row-text"><strong>${esc(s.label)}</strong><span class="small muted">${esc(labels)} in one sign-in</span></div>${btn}</li>`;
    }).filter(Boolean).join("");
  }

  function accountsBody() {
    const list = accounts(), apps = workApps(), suites = suiteRows();
    const suiteList = suites ? `<ul class="onb-list">${suites}</ul>` : "";
    const privacy = `<p class="onb-privacy">${icon("shield")}<span>${esc(PRIVACY)}</span></p>`;
    const more = apps.length ? `<h2 class="onb-group">Your work apps</h2><ul class="onb-list">${accountRows(apps)}</ul>` : "";
    if (!list.length) return `<p class="onb-wait">Mail and calendar are not set up on this server yet. Your organisation's owner adds them.</p>${suiteList}${more}${privacy}`;
    return `${suiteList}<ul class="onb-list">${accountRows(list)}</ul>${more}${privacy}`;
  }

  /** One row per account: its tile, name and Connect, or Connected. @param {ReturnType<typeof accounts>} list */
  function accountRows(list) {
    return list.map(({ c, label, sub }) => {
      const st = stateOf(c), on = st === "connected";
      const act = on ? `<span class="onb-ok">${icon("done")}Connected</span>`
        : st === "connecting" ? `<button type="button" data-act="connect-page" data-url="${esc(Connecting[c.name] || "")}">Finish sign-in</button>`
        : st === "needs_attention" ? `<button type="button" data-act="connect" data-app="${esc(c.name)}">Sign in again</button>`
        : `<button type="button" class="primary" data-act="connect" data-app="${esc(c.name)}" aria-label="Connect ${esc(label)}">Connect</button>`;
      return `<li class="onb-row" data-account="${esc(c.name)}">${tile(c)}<div class="onb-row-text"><strong>${esc(on && c.account ? c.account : label)}</strong><span class="small muted">${esc(on ? label : sub)}</span></div>${act}</li>`;
    }).join("");
  }

  /** One idea, with the card's own answers. @param {any} i */
  function ideaRow(i) {
    const d = i.details || {}, what = keeps(d) ? rule(d) : d.plan || d.text || "";
    const acts = i.can_respond ? `<div class="onb-idea-acts"><button type="button" data-item="${esc(i.id)}" data-decision="reject">Not now</button><button type="button" class="primary" data-item="${esc(i.id)}" data-decision="accept">Start</button></div>` : "";
    return `<li class="onb-row" data-idea="${esc(i.id)}"><span class="onb-ico">${icon(keeps(d) ? "calendar" : "tasks")}</span><div class="onb-row-text"><strong>${esc(d.title || i.summary)}</strong>${what ? `<span class="small muted">${esc(what)}</span>` : ""}</div>${acts}</li>`;
  }

  function magnusBody() {
    const ideas = ExploreIdeas.open(App.inbox);
    const group = (/** @type {string} */ title, /** @type {any[]} */ list) => list.length ? `<h2 class="onb-group">${esc(title)}</h2><ul class="onb-list">${list.map(ideaRow).join("")}</ul>` : "";
    const shown = ideas.length ? group("Keep running", ideas.filter(i => keeps(i.details))) + group("Hand off now", ideas.filter(i => !keeps(i.details)))
      : `<p class="onb-wait">${icon("sparkles")}<span>${esc(IDEAS_WAIT)}</span></p>`;
    return `${shown}<div class="onb-more"><a href="#/routines" data-onb-routines>Browse routines</a><button type="button" data-onb-find>Find me something to take on</button></div>`;
  }

  /** What the current screen shows, to draw it again only when that changed. */
  function signature() {
    const k = key(), c = context();
    if (c) return JSON.stringify([k, OnbContext.signature(c)]);
    if (k === "accounts") return JSON.stringify([k, [...accounts(), ...workApps()].map(a => [a.c.name, stateOf(a.c), a.c.account])]);
    if (k === "reach") return JSON.stringify([k, state.channels]);
    if (k === "magnus") return JSON.stringify([k, ExploreIdeas.open(App.inbox).map(i => [i.id, i.can_respond])]);
    return k;
  }

  const anyConnected = () => [...accounts(), ...workApps()].some(a => stateOf(a.c) === "connected");

  /** The button that leaves a screen: Continue once something is done there. */
  function foot() {
    const k = key();
    if (k === "magnus") return `<button type="button" class="primary" data-onb-finish>Finish setup</button>`;
    if (context()) return `<button type="button" data-onb-next>Skip for now</button><button type="button" class="primary" data-ctx-save>Save and continue</button>`;
    const done = k === "accounts" ? anyConnected() : state.channels.some(c => c.linked);
    return done ? `<button type="button" class="primary" data-onb-next>Continue</button>` : `<button type="button" data-onb-next>Skip for now</button>`;
  }

  /** @param {HTMLDialogElement} d */
  function draw(d) {
    const list = steps(), s = list[state.step], k = s.key, c = context();
    const body = c ? OnbContext.body(c, d) : k === "accounts" ? accountsBody() : k === "reach" ? reachHtml(state.channels) : magnusBody();
    const dots = list.map((_, n) => `<span class="onb-dot${n === state.step ? " on" : n < state.step ? " done" : ""}"></span>`).join("");
    state.drawn = signature();
    paint(d, `<div class="onb" data-step="${esc(k)}">
      <header class="onb-top">${state.step ? `<button type="button" class="icon-btn onb-back" data-onb-back aria-label="Back">${icon("back")}</button>` : `<span class="onb-back"></span>`}
        <div class="onb-dots" role="img" aria-label="Step ${state.step + 1} of ${list.length}">${dots}</div>
        <button type="button" class="icon-btn onb-close" data-onb-close aria-label="Close setup">${icon("close")}</button></header>
      <section class="onb-lead"><p class="onb-step">Step ${state.step + 1} of ${list.length}</p><h1>${esc(s.title)}</h1><p class="onb-sub">${esc(s.sub)}</p></section>
      <section class="onb-pane">${body}</section>
      <footer class="onb-foot">${foot()}</footer>
    </div>`);
  }

  /** Show another screen; the channels are asked again on the way in. @param {HTMLDialogElement} d @param {number} step */
  async function go(d, step) {
    state.step = Math.max(0, Math.min(steps().length - 1, step));
    if (key() === "reach") state.channels = await channels();
    draw(d);
    // While Magnus reads, a context screen shows what it finds as it arrives.
    OnbContext.poll(() => d.open && !!context(), () => { if (d.open && context() && signature() !== state.drawn) draw(d); });
  }

  /** Close, and land in the welcome conversation, or a new one. @param {HTMLDialogElement} d */
  async function finish(d) {
    d.close();
    const info = typeof Welcome !== "undefined" ? await Welcome.start().catch(() => null) : null;
    location.hash = info?.welcome_thread ? `#/chat/${enc(info.welcome_thread)}` : "#/chat/new";
  }

  function dialog() {
    let d = /** @type {?HTMLDialogElement} */ (document.getElementById("onboarding"));
    if (d) return d;
    d = document.createElement("dialog");
    d.id = "onboarding";
    d.className = "onb-dialog";
    d.setAttribute("aria-label", "Set up Magnus");
    document.body.appendChild(d);
    bindConnectorActs(d);
    const dlg = d;
    d.addEventListener("click", async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      if (t.closest("[data-onb-close]")) {
        dlg.close();
        if (newcomer() && anyConnected() && typeof Welcome !== "undefined") Welcome.start().catch(() => null);
        return;
      }
      if (t.closest("[data-onb-back]")) { await go(dlg, state.step - 1); return; }
      if (t.closest("[data-onb-next]")) { await go(dlg, state.step + 1); return; }
      const c = context();
      if (c && t.closest("[data-ctx-save]")) { if (await OnbContext.save(c, dlg)) await go(dlg, state.step + 1); return; }
      if (c && await OnbContext.click(e, c, dlg, () => draw(dlg))) return;
      if (t.closest("[data-onb-finish]")) { await finish(dlg); return; }
      if (t.closest("[data-onb-routines]")) { dlg.close(); return; }
      if (t.closest("[data-onb-find]")) { dlg.close(); await startChatWith(FIND_PROMPT); return; }
      await reachClick(e, async () => { state.channels = await channels(); draw(dlg); });
    });
    // Drawn again when what it shows changed: a sign-in finished, an idea
    // arrived or was answered (every paint says so, app.js).
    window.addEventListener("magnus-render", () => { if (dlg.open && signature() !== state.drawn) draw(dlg); });
    return d;
  }

  /** Open the flow at its first screen. */
  async function open() {
    const [list, chans, explicit] = await Promise.all([
      Resources.read("Apps", "/v1/connectors", "connectors", true).catch(() => null),
      channels(),
      Server.account.totp().then((/** @type {any} */ s) => !!s?.timezone_explicit).catch(() => false),
    ]);
    if (Array.isArray(list)) { state.connectors = list; App.connectors = list; }
    state.channels = chans;
    if (!App.prefs) App.prefs = await Server.preferences.get().catch(() => null);
    // The zone the person chose stands; otherwise this device's.
    await OnbContext.load({ tz: explicit && App.prefs?.timezone ? App.prefs.timezone : deviceTimezone() });
    state.company = OnbContext.companyDue();
    state.step = 0;
    const d = dialog();
    draw(d);
    if (!d.open) d.showModal();
  }

  /** Once, for a newcomer, as the first sign-in ends. */
  async function firstRun() {
    if (load("guide-opened", false) || load("guide", {}).hidden || !newcomer()) return;
    save("guide-opened", true);
    await open().catch(() => {});
  }

  return { open, firstRun, channels, reachHtml, reachClick, keeps, PRIVACY };
})();

route(/^#\/start$/, async () => {
  await Onboarding.open();
  if (location.hash === "#/start") location.hash = "#/home";
});
