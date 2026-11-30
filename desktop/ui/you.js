// The person's own page, #/you (decisions/2026-11-28-onboarding-in-magnus.md,
// 2026-11-29-onboarding-gathers-context.md): what Magnus knows and uses about
// them, drawn from where each is kept. Magnus noticed (proposals from their
// apps, each kept or called wrong here, with the onboarding's rows and Keep,
// onboarding-context.js), About you, how they work, how to reach them, their
// connected accounts, what Magnus remembers, and their routines.
"use strict";

const YouPage = (() => {
  /** What Magnus noticed and has not been answered yet; none on a server without it. */
  async function noticed() {
    try { return (await Server.onboarding.noticed())?.noticed || []; }
    catch { return []; }
  }

  /** About you as saved; empty on a server without it. */
  async function about() {
    try { return await Server.onboarding.about(); }
    catch { return null; }
  }

  /** About you's answers, each with its label. @param {any} a */
  function aboutList(a) {
    const rows = [["Role", a?.role], ["Looks after", a?.looks_after], ["Priorities now", (a?.priorities || []).join("; ")], ["Deals with most", a?.deals_with], ["How Magnus works with you", a?.work_with]].filter(([, v]) => v);
    return rows.length ? `<dl class="you-kv">${rows.map(([k, v]) => `<dt>${esc(k)}</dt><dd>${esc(v)}</dd>`).join("")}</dl>`
      : `<p class="small muted">Nothing yet. Tell Magnus your role, what you look after and who you work with.</p>`;
  }

  /** @param {any} m */
  const factRow = m => `<li class="onb-row" data-fact="${esc(m.id)}"><div class="onb-row-text"><strong>${esc(m.fact || "(stored fact)")}</strong>
    <span class="small muted">${m.topic ? `${esc(m.topic)} · ` : ""}${esc(when(m.at))}</span></div><button type="button" data-act="mem-forget" data-id="${esc(m.id)}">Forget</button></li>`;

  /** @param {any} c */
  const accountRow = c => `<li class="onb-row">${tile(c)}<div class="onb-row-text"><strong>${esc(c.account || c.title)}</strong><span class="small muted">${esc(c.title)}</span></div><a href="#/library/${enc(c.name)}">Manage</a></li>`;

  /** @param {any} sc */
  const routineRow = sc => `<li class="onb-row"><span class="onb-ico">${icon("calendar")}</span><div class="onb-row-text"><a href="#/schedules" data-open="schedule:${esc(sc.id)}"><strong>${esc(sc.title)}</strong></a>
    <span class="small muted">${esc(rule(sc))}${sc.paused ? " · Paused" : ""}</span></div></li>`;

  /** @param {string} title @param {string} link @param {string} body */
  const section = (title, link, body) => `<section class="you-sect"><div class="you-head"><h2>${esc(title)}</h2>${link}</div>${body}</section>`;

  /** @param {HTMLElement} main */
  async function show(main) {
    // A kept fact shows at once, before the memory list has it; an answered proposal hides at once.
    /** @type {any[]} */
    const kept = [];
    /** @type {Set<string>} */
    const answered = new Set();
    /** The proposals as last drawn. @type {any[]} */
    let shown = [];
    const draw = async () => {
      const [prefs, mem, list, rawSeen, chans, mine] = await Promise.all([
        Server.preferences.get().catch(() => App.prefs || {}),
        Server.memory.list().catch(() => ({ memory: [] })),
        Resources.read("Apps", "/v1/connectors", "connectors", true).catch(() => null),
        noticed(),
        Onboarding.channels(),
        about(),
        Welcome.refresh(),
      ]);
      const seen = rawSeen.filter((/** @type {any} */ x) => !answered.has(x.id));
      shown = seen;
      App.noticedCount = seen.length;
      if (typeof sidebar === "function") sidebar();
      App.prefs = prefs;
      const stored = [...(mem.memory || [])].reverse(); // newest first
      const facts = [...kept.filter(f => !stored.some((/** @type {any} */ m) => m.id === f.id)), ...stored];
      const apps = (Array.isArray(list) ? list : App.connectors || []).filter((/** @type {any} */ c) => c.for_you !== false && c.state === "connected");
      const wh = prefs?.working_hours || { start: "09:00", end: "17:00" };
      const sched = OnbContext.scheduleLine(prefs?.scheduling || null);
      const routines = (App.schedules || []).filter((/** @type {any} */ sc) => !sc.ended);
      const reading = Welcome.reading() ? `<p class="onb-wait">${icon("sparkles")}<span>Magnus is still reading your connected apps.</span></p>` : "";
      paint(main, `<div class="you-page"><h1>You</h1><p class="muted">What Magnus knows and uses about you. Change any of it here or in Settings.</p>
        ${section("Magnus noticed", "", `${reading}${seen.length ? `<ul class="onb-list">${seen.map((/** @type {any} */ n) => OnbContext.row(n)).join("")}</ul>`
          : reading ? "" : `<p class="small muted">Nothing new. What Magnus notices in your apps waits here until you keep it or call it wrong.</p>`}`)}
        ${section("About you", `<a href="#/start">Edit</a>`, aboutList(mine))}
        ${section("How you work", `<a href="#/start">Edit</a>`, `<dl class="you-kv"><dt>Time zone</dt><dd>${esc(prefs?.timezone || "UTC")} <a href="#/settings/account">Edit</a></dd>
          <dt>Working hours</dt><dd>${esc(wh.start || "09:00")}–${esc(wh.end || "17:00")} <a href="#/settings/notifications">Edit</a></dd>${sched ? `<dt>Meetings</dt><dd>${esc(sched)}</dd>` : ""}</dl>`)}
        ${section("How to reach you", "", Onboarding.reachHtml(chans))}
        ${section("Connected accounts", `<a href="#/library">Apps</a>`, apps.length ? `<ul class="onb-list">${apps.map(accountRow).join("")}</ul>` : `<p class="small muted">Nothing connected yet. <a href="#/start">Connect your work</a>.</p>`)}
        ${section("What Magnus remembers", `<a href="#/settings/memory">Memory &amp; Promises</a>`, facts.length ? `<ul class="onb-list">${facts.map(factRow).join("")}</ul>` : `<p class="small muted">Nothing yet. Tell Magnus something to remember in any conversation.</p>`)}
        ${section("Your routines", `<a href="#/routines">Browse routines</a>`, routines.length ? `<ul class="onb-list">${routines.map(routineRow).join("")}</ul>` : `<p class="small muted">No routines yet.</p>`)}
      </div>`);
    };
    main.onclick = async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      if (await Onboarding.reachClick(e, draw)) return;
      const b = /** @type {?HTMLButtonElement} */ (t.closest("button[data-noticed-act], button[data-act=mem-forget]"));
      if (!b) return;
      b.disabled = true;
      try {
        if (b.dataset.act === "mem-forget") { await Server.memory.forget(b.dataset.id); kept.splice(0, kept.length, ...kept.filter(f => f.id !== b.dataset.id)); toast("Forgotten."); }
        else {
          const id = b.closest("[data-noticed]")?.getAttribute("data-noticed") || "";
          // One drawn before the list was last asked for is answered by its id.
          const n = shown.find(x => x.id === id) || { id, kind: "", statement: "", sources: [], at: "" };
          if (b.dataset.noticedAct === "keep") { const r = await OnbContext.keep(n); if (r?.fact) kept.unshift(r.fact); toast("Kept."); }
          else { await OnbContext.wrong(n); toast("Marked wrong."); }
          if (id) answered.add(id);
        }
        await draw();
      } catch (err) { toast(/** @type {Error} */ (err).message); b.disabled = false; }
    };
    App.redraw = draw;
    onLeave(() => { App.redraw = null; });
    await draw();
  }

  return { show };
})();

route(/^#\/you$/, main => YouPage.show(main));
