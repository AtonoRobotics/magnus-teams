// The routine catalogue (#/routines): ready-made routines a person installs
// with one tap. The entries are files in catalog/routines/, checked by the
// server and sent as one wire type (crates/magnus/src/routines.rs,
// GET /v1/routines/catalog), the ones the person can run first. Installing
// one makes a schedule through the schedule API with the entry's
// instructions, inputs filled in, as its task; an on-demand one starts a
// chat with them instead. When the person's company has a Slack report
// channel, a checkbox has the routine post its report there: one sentence
// added to its instructions, so the post is the routine's own `slack_report`
// call and waits for approval as any send does. Styles: routines.css.

/**
 * @typedef {{ id: string, name: string, connected: boolean }} RoutineApp
 * @typedef {{ key: string, label: string, placeholder: string, default?: string }} RoutineInput
 * @typedef {{ id: string, title: string, outcome: string, category: string, requires: RoutineApp[], available: boolean, when: string, inputs: RoutineInput[], per_account: boolean, instructions: string }} RoutineEntry
 */

const RoutineCatalogue = (() => {
  /** The `when` of a routine the person starts themselves. */
  const ON_DEMAND = "on-demand";
  /** What a routine's instructions gain when its report goes to the
   * channel (`ROUTINE_SENTENCE`, channels/slack/report.rs). */
  const REPORT_SENTENCE = "When it is done, post the report to the company's Slack report channel with slack_report.";

  /** The catalogue as last read. @type {?RoutineEntry[]} */
  let cached = null;
  const state = {
    /** The entry whose install panel is open. */
    open: "",
    /** What went wrong installing the open one. */
    error: "",
    busy: false,
    /** Values typed, by `id:key`. @type {Record<string, string>} */
    values: {},
    /** Times chosen, by id. @type {Record<string, string>} */
    times: {},
    /** The person's Slack report channel ("#name"), when they have one. */
    report: "",
    /** Shared projects the person collaborates in (`{ id, name }[]`). @type {Array<{id: string, name: string}>} */
    sharedProjects: [],
    /** Whether each entry posts its report there, by id. @type {Record<string, boolean>} */
    post: {},
    /** Selected shared project id for `shared_report`, by entry id. @type {Record<string, string>} */
    sharedTarget: {},
  };

  /** @returns {Promise<RoutineEntry[]>} */
  async function load() {
    const r = await Server.routines.catalog();
    cached = Array.isArray(r?.routines) ? r.routines : [];
    return cached;
  }

  /** The person's Slack report channel, or "" (the server offers none, or
   * it cannot be read: the routine is installed without it). */
  async function reportChannel() {
    try {
      const r = await Server.reach.list();
      return String((r?.channels || []).find((/** @type {any} */ c) => c.id === "slack" && c.report)?.report || "");
    } catch { return ""; }
  }

  /** Shared projects the signed-in collaborator can report into (`role !== "guest"`). */
  async function reportWorkspaces() {
    try {
      const list = await Server.workspaces?.list?.();
      return Array.isArray(list) ? list.filter((/** @type {any} */ w) => w && w.id && w.role !== "guest").map((/** @type {any} */ w) => ({ id: String(w.id), name: String(w.name || w.id) })) : [];
    } catch { return []; }
  }

  /** A schedule's words split into what comes before its time, and the time. @param {string} when */
  function splitWhen(when) {
    const m = /^(.*?)(\d{1,2}:\d{2})$/.exec(String(when || "").trim());
    return m ? { prefix: m[1], time: m[2].padStart(5, "0") } : { prefix: "", time: "" };
  }

  /** When an entry runs, in plain words: a schedule's own words (`rule`, app-chat.js). @param {string} when */
  const whenLabel = when => when === ON_DEMAND ? "When you start it" : rule({ daily_at: when });

  /** @param {RoutineEntry} e @param {RoutineInput} i */
  const valueOf = (e, i) => state.values[`${e.id}:${i.key}`] ?? i.default ?? "";

  /** The instructions with the inputs filled in, and the report channel's
   * sentence when its box is ticked. @param {RoutineEntry} e */
  function filled(e) {
    const text = e.instructions.replace(/\{([a-z_]+)\}/g, (all, key) => {
      const i = e.inputs.find(x => x.key === key);
      return i ? (valueOf(e, i).trim() || i.placeholder) : all;
    });
    const out = [text.trim()];
    if (state.report && state.post[e.id]) out.push(REPORT_SENTENCE);
    const wsId = state.sharedTarget[e.id] || "";
    const ws = wsId ? state.sharedProjects.find(w => w.id === wsId) : null;
    if (ws) out.push(`When it is done, post the report to the "${ws.name}" shared project with shared_report (workspace "${ws.id}").`);
    return out.length > 1 ? out.join(" ") : text;
  }

  /** The schedule words with the chosen time. @param {RoutineEntry} e */
  function chosenWhen(e) {
    const { prefix, time } = splitWhen(e.when);
    const t = (state.times[e.id] || time).trim();
    return /^\d{1,2}:\d{2}$/.test(t) ? `${prefix}${t}` : e.when;
  }

  /** A schedule of this entry the person already has. @param {RoutineEntry} e */
  function installed(e) {
    const schedules = typeof App !== "undefined" && Array.isArray(App.schedules) ? App.schedules : [];
    return schedules.find((/** @type {any} */ s) => !s.ended && String(s.title || "").startsWith(e.title)) || null;
  }

  /** The apps an unavailable entry needs, each linked to its Library page. @param {RoutineEntry} e */
  function connectLine(e) {
    const links = e.requires.map(a => `<a href="#/library/${enc(a.id)}">${esc(a.name)}</a>`);
    return `<p class="routine-needs">Connect ${links.join(" or ")} to use this.</p>`;
  }

  /** @param {RoutineEntry} e */
  function panelHtml(e) {
    const { time } = splitWhen(e.when);
    const demand = e.when === ON_DEMAND;
    const fields = e.inputs.map(i => `<label class="routine-field"><span>${esc(i.label)}</span><input type="text" data-routine-input="${esc(e.id)}:${esc(i.key)}" placeholder="${esc(i.placeholder)}" value="${esc(valueOf(e, i))}"></label>`).join("");
    const at = demand ? "" : `<label class="routine-field"><span>${esc(whenLabel(e.when).replace(/ at \d{1,2}:\d{2}$/, ""))} at</span><input type="time" data-routine-time="${esc(e.id)}" value="${esc(state.times[e.id] || time)}"></label>`;
    const accounts = e.per_account ? e.requires.filter(a => a.connected) : [];
    const post = state.report ? `<label class="routine-check"><input type="checkbox" data-routine-report="${esc(e.id)}"${state.post[e.id] ? " checked" : ""}> Post the report to ${esc(state.report)}</label>` : "";
    const chosenWs = state.sharedTarget[e.id] || "";
    const sharedPost = state.sharedProjects.length
      ? `<label class="routine-field"><span>Post report to shared project</span><select data-routine-shared="${esc(e.id)}"><option value="">Keep private (don't post)</option>${state.sharedProjects.map(w => `<option value="${esc(w.id)}"${chosenWs === w.id ? " selected" : ""}>${esc(w.name)}</option>`).join("")}</select></label>`
      : "";
    return `<div class="routine-install" data-install-for="${esc(e.id)}">
      ${fields}${at}${post}${sharedPost}
      ${accounts.length > 1 ? `<p class="routine-note">It runs once for each of your accounts: ${esc(accounts.map(a => a.name).join(" and "))}.</p>` : ""}
      <details class="routine-what"><summary>What Magnus will do</summary><p>${esc(filled(e))}</p></details>
      ${state.error ? `<p class="routine-error" role="alert">${esc(state.error)}</p>` : ""}
      <div class="routine-actions">
        <button type="button" class="primary" data-routine-install="${esc(e.id)}"${state.busy ? " disabled" : ""}>${demand ? "Start now" : "Install"}</button>
        <button type="button" class="link" data-routine-cancel>Cancel</button>
      </div>
    </div>`;
  }

  /** @param {RoutineEntry} e */
  function cardHtml(e) {
    const have = installed(e);
    const open = state.open === e.id;
    const action = !e.available ? connectLine(e)
      : open ? panelHtml(e)
      : `<div class="routine-actions">${have ? `<a href="#/briefing" class="routine-manage">Installed · manage</a>` : ""}<button type="button" class="${have ? "" : "primary"}" data-routine-open="${esc(e.id)}">${e.when === ON_DEMAND ? "Start" : have ? "Install again" : "Install"}</button></div>`;
    return `<article class="routine-card${e.available ? "" : " routine-off"}" data-routine="${esc(e.id)}">
      <div class="routine-top"><h3>${esc(e.title)}</h3><span class="chip">${esc(whenLabel(e.when))}</span></div>
      <p class="routine-outcome">${esc(e.outcome)}</p>
      ${action}
    </article>`;
  }

  /** The page: what the person can run, by category, then what needs an app. @param {RoutineEntry[]} list */
  function pageHtml(list) {
    /** @param {RoutineEntry[]} part */
    const byCategory = part => {
      /** @type {string[]} */ const order = [];
      /** @type {Record<string, RoutineEntry[]>} */ const groups = {};
      for (const e of part) { if (!groups[e.category]) { groups[e.category] = []; order.push(e.category); } groups[e.category].push(e); }
      return order.map(c => `<section class="routine-group" aria-label="${esc(c)}"><h3 class="routine-category">${esc(c)}</h3><div class="routine-grid">${groups[c].map(cardHtml).join("")}</div></section>`).join("");
    };
    const ready = list.filter(e => e.available), later = list.filter(e => !e.available);
    return `<div class="routines-page">
      <header class="routines-head">
        <h1>Routines</h1>
        <p class="muted">Ready-made work Magnus takes on for you. Install one and it runs on its schedule; anything it would send waits for your approval. Your installed routines are in <a href="#/briefing">Briefing and routines</a>.</p>
      </header>
      ${ready.length ? `<h2 class="routine-part">Ready to install</h2>${byCategory(ready)}` : ""}
      ${later.length ? `<h2 class="routine-part">Connect an app to use</h2>${byCategory(later)}` : ""}
      ${list.length ? "" : `<p class="muted">No routines are available on this server.</p>`}
    </div>`;
  }

  /** Make the schedules (one for each account when it runs per account), or start the chat. @param {RoutineEntry} e */
  async function install(e) {
    const missing = e.inputs.find(i => !valueOf(e, i).trim());
    if (missing) throw new Error(`Fill in "${missing.label}" first.`);
    const text = filled(e);
    if (e.when === ON_DEMAND) {
      App.appSearch = text;
      App.sendOnOpen = true;
      location.hash = "#/chat/new";
      return null;
    }
    const daily_at = chosenWhen(e);
    const accounts = e.per_account ? e.requires.filter(a => a.connected) : [];
    const runs = accounts.length > 1 ? accounts.map(a => ({ title: `${e.title} · ${a.name}`, text: `${text} Work in my ${a.name} account.` })) : [{ title: e.title, text }];
    for (const r of runs) await Server.schedules.create({ ...r, daily_at });
    // The new schedules show as installed once the lists are read again.
    if (typeof refresh === "function") await refresh().catch(() => {});
    return `Installed "${e.title}": ${whenLabel(daily_at)}.`;
  }

  /** @param {HTMLElement} main @param {string} [focus] an entry to open */
  async function show(main, focus) {
    const seq = typeof App !== "undefined" ? App.seq : 0;
    let list;
    try { [list, state.report, state.sharedProjects] = await Promise.all([load(), reportChannel(), reportWorkspaces()]); } catch (err) { paint(main, `<div class="routines-page"><h1>Routines</h1><p class="routine-error">${esc(/** @type {Error} */ (err).message || "The routines could not be read.")}</p></div>`); return; }
    if (typeof App !== "undefined" && seq !== App.seq) return;
    if (focus && list.some(e => e.id === focus && e.available)) { state.open = focus; state.error = ""; }
    const draw = () => paint(main, pageHtml(list));
    draw();
    if (state.open && state.open === focus) main.querySelector?.(`[data-routine="${focus}"]`)?.scrollIntoView?.({ block: "center" });
    main.onclick = async ev => {
      const t = /** @type {HTMLElement} */ (ev.target);
      const opener = t.closest("[data-routine-open]");
      if (opener) { state.open = /** @type {HTMLElement} */ (opener).dataset.routineOpen || ""; state.error = ""; draw(); return; }
      if (t.closest("[data-routine-cancel]")) { state.open = ""; state.error = ""; draw(); return; }
      const go = t.closest("[data-routine-install]");
      if (!go || state.busy) return;
      const e = list.find(x => x.id === /** @type {HTMLElement} */ (go).dataset.routineInstall);
      if (!e) return;
      state.busy = true; state.error = ""; draw();
      try {
        const done = await install(e);
        state.open = "";
        if (done && typeof toast === "function") toast(done);
      } catch (err) {
        state.error = /** @type {Error} */ (err).message || "It could not be installed.";
      } finally {
        state.busy = false;
        if (main.isConnected !== false) draw();
      }
    };
    main.oninput = ev => {
      const t = /** @type {HTMLInputElement} */ (ev.target);
      if (t.dataset?.routineInput) state.values[t.dataset.routineInput] = t.value;
      else if (t.dataset?.routineTime) state.times[t.dataset.routineTime] = t.value;
    };
    // Ticking the box or picking a shared project changes what Magnus will do: shown again at once.
    main.onchange = ev => {
      const t = /** @type {HTMLInputElement|HTMLSelectElement} */ (ev.target);
      if (t.dataset?.routineReport) {
        state.post[t.dataset.routineReport] = !!/** @type {HTMLInputElement} */ (t).checked;
        draw();
      } else if (t.dataset?.routineShared) {
        state.sharedTarget[t.dataset.routineShared] = t.value;
        draw();
      }
    };
  }

  /** A few routines the person can install now, for Explore. @param {number} n */
  function teaserHtml(n) {
    const ready = (cached || []).filter(e => e.available).slice(0, n);
    return `<section class="routine-teaser" aria-label="Routines">
      <div class="spread"><strong>Routines</strong><a href="#/routines" class="small">Browse routines →</a></div>
      ${ready.length ? `<ul>${ready.map(e => `<li><a href="#/routines/${enc(e.id)}"><strong>${esc(e.title)}</strong><span class="small muted">${esc(e.outcome)}</span></a></li>`).join("")}</ul>` : `<p class="small muted">Ready-made work Magnus can take on, from your inbox to month end.</p>`}
    </section>`;
  }

  return { ON_DEMAND, REPORT_SENTENCE, load, show, teaserHtml, whenLabel, filled, chosenWhen, install, cached: () => cached };
})();
