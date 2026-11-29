// The new-conversation hero (the greeting and its ways in) and the Explore
// page (#/explore): Magnus's ideas from the person's connected apps, a scan
// for new ones, the apps themselves, and a few routines from the routine
// catalogue (routine-catalogue.js, #/routines).

const Discover = (() => {
  /** How many routines Explore shows before "Browse routines". */
  const EXPLORE_ROUTINES = 4;

  const state = { scanMsg: "", scanning: false };

  function firstName() {
    const heading = typeof Theme !== "undefined" && Theme.get?.()?.features?.introHeading;
    if (heading) return heading;
    const n = (typeof App !== "undefined" && App.me?.name ? App.me.name : "").trim().split(/\s+/)[0];
    return n ? `Hello, ${n}` : "Hello";
  }

  function bannerHtml() {
    return `<div class="hello-banner" aria-hidden="true">
      <img class="hero-img-ag" src="hero-antigravity.webp" alt="">
      <img class="hero-img-gem" src="hero-gemini.webp" alt="">
      <div class="hello-banner-overlay"></div>
    </div>`;
  }

  function heroHtml() {
    return `<div class="hello-hero">
      <div class="hello-head">
        ${bannerHtml()}
        <h1 class="hello-title">${esc(firstName())}</h1>
        <p class="hello-sub">Your autonomous digital worker — connected to your apps, equipped with a cloud computer, and always asking before acting.</p>
        <div class="hello-caps">
          <a href="#/library" class="hello-cap">${icon("grid")}<span>Connect apps</span></a>
          <a href="#/routines" class="hello-cap">${icon("calendar")}<span>Browse routines</span></a>
          <button type="button" class="hello-cap" data-open-setup>${icon("shield")}<span>How Magnus works</span></button>
        </div>
      </div>
      <div class="hello-pillars">
        <div class="hello-pillar"><strong>1. Give a goal</strong><span class="small muted">Magnus plans multi-step work across your apps &amp; Cloud Computer.</span></div>
        <div class="hello-pillar"><strong>2. Runs on schedule</strong><span class="small muted">Turn any workflow into a daily check or multi-day follow-up.</span></div>
        <div class="hello-pillar"><strong>3. Pauses for your OK</strong><span class="small muted">Sending emails, moving invites, or ordering always asks first.</span></div>
      </div>
    </div>`;
  }

  /** @param {Event} ev */
  function handleHeroClick(ev) {
    const t = /** @type {HTMLElement} */ (ev.target);
    if (t.closest("[data-open-setup]")) { ev.preventDefault(); if (typeof openSetupWizard === "function") openSetupWizard().catch(() => {}); return true; }
    return false;
  }

  /** @param {HTMLElement} main */
  async function show(main) {
    const seq = typeof App !== "undefined" ? App.seq : 0;
    const [connectors] = await Promise.all([
      Resources.read("Apps", "/v1/connectors", "connectors", true).catch(() => []),
      typeof RoutineCatalogue !== "undefined" ? RoutineCatalogue.load().catch(() => []) : [],
    ]);
    if (typeof App !== "undefined" && seq !== App.seq) return;
    const mine = (connectors || []).filter((/** @type {any} */ c) => c.for_you !== false);
    const connected = mine.filter((/** @type {any} */ c) => c.state === "connected");

    const ideasMarkup = () => typeof ExploreIdeas !== "undefined" && typeof card === "function" ? ExploreIdeas.html(App.inbox, i => card(i)) : "";
    const scanMarkup = () => state.scanMsg ? `<p class="small muted explore-scan-msg">${esc(state.scanMsg)}</p>` : "";

    const pageHtml = () => {
      const appStrip = mine.slice(0, 8).map((/** @type {any} */ c) => {
        const on = c.state === "connected";
        return `<a href="#/library/${enc(c.name)}" class="explore-app${on ? " on" : ""}"><span>${esc(c.title || c.name)}</span><span class="chip ${on ? "ok" : ""}">${on ? "Connected" : "Connect"}</span></a>`;
      }).join("");
      return `<div class="explore-page">
        <div class="explore-hero">
          <div>
            <h1>Explore what Magnus can do</h1>
            <p class="muted">Live ideas from your connected apps, and ready-made routines to hand over.</p>
            ${scanMarkup()}
          </div>
          <div class="row">
            <button type="button" class="primary" data-explore-scan ${state.scanning ? "disabled" : ""}>${state.scanning ? "Scanning…" : "Scan for new ideas"}</button>
            <button type="button" data-open-setup>Setup guide</button>
          </div>
        </div>
        <div data-explore-ideas>${typeof ExploreIdeas !== "undefined" && typeof card === "function" ? ExploreIdeas.html(App.inbox, i => card(i)) : ""}</div>
        <section class="explore-apps" aria-label="Connected apps">
          <div class="spread"><strong>Your connected apps <span class="muted small">(${connected.length} connected)</span></strong><a href="#/library" class="small">Manage all apps →</a></div>
          <div class="explore-app-row">${appStrip || '<span class="small muted">No apps configured on this server yet.</span>'}</div>
        </section>
        ${typeof RoutineCatalogue !== "undefined" ? RoutineCatalogue.teaserHtml(EXPLORE_ROUTINES) : ""}
      </div>`;
    };

    let lastScanMarkup = "";
    // Once drawn, a redraw patches the ideas, the scan button and its note in
    // place: a background redraw does not repaint the page.
    const draw = () => {
      const nextScan = scanMarkup();
      if (typeof main.querySelector === "function" && main.querySelector(".explore-page")) {
        const ideasBox = main.querySelector("[data-explore-ideas]");
        if (ideasBox) paint(ideasBox, ideasMarkup());
        const scanBtn = /** @type {?HTMLButtonElement} */ (main.querySelector("[data-explore-scan]"));
        if (scanBtn) {
          scanBtn.disabled = !!state.scanning;
          scanBtn.textContent = state.scanning ? "Scanning…" : "Scan for new ideas";
        }
        if (nextScan !== lastScanMarkup) {
          const heroText = main.querySelector(".explore-hero > div");
          const existing = main.querySelector(".explore-scan-msg");
          if (existing) existing.remove();
          if (heroText && nextScan) heroText.insertAdjacentHTML("beforeend", nextScan);
          lastScanMarkup = nextScan;
        }
        main._html = pageHtml();
        return;
      }
      lastScanMarkup = nextScan;
      paint(main, pageHtml());
    };

    draw();
    // An idea started or dismissed here redraws it, from the inbox as the
    // server has it then.
    if (typeof App !== "undefined" && typeof onLeave === "function") {
      const redraw = async () => { if (typeof pollInbox === "function") await pollInbox(); draw(); };
      App.redraw = redraw;
      onLeave(() => { if (App.redraw === redraw) App.redraw = null; });
    }
    main.onclick = async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      if (t.closest("[data-explore-scan]")) {
        if (state.scanning) return;
        state.scanning = true;
        state.scanMsg = "Starting a read-only scan of your connected apps…";
        draw();
        try {
          const res = typeof Server !== "undefined" && Server.explore?.scan ? await Server.explore.scan() : null;
          state.scanMsg = res?.started
            ? "Scanning your apps in the background — new ideas will appear in For you."
            : "A scan is already running or paused by the kill switch.";
        } catch {
          state.scanMsg = "Could not start scan right now. Try again in a moment.";
        } finally {
          state.scanning = false;
          draw();
        }
        return;
      }
      if (t.closest("[data-open-setup]")) { if (typeof openSetupWizard === "function") openSetupWizard().catch(() => {}); }
    };
  }

  return { heroHtml, handleHeroClick, show };
})();
