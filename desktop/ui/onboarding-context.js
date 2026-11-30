// The onboarding's three context screens (decisions/2026-11-29-onboarding-
// gathers-context.md): About you, Your company and How you work. Evidence
// first: each lists what Magnus noticed in the person's apps for it, with
// Keep, Edit and Wrong, and below that the fields for whatever was not
// found. Keep and Save write the stores the app already has: memory facts
// and a relationship note (About you), the company document (Your company,
// admins and owners only) and the preferences (How you work). While Magnus
// is still reading, the screens ask again every NOTICED_POLL_MS. The You
// page shares the proposal rows and Keep (you.js).
"use strict";

const OnbContext = (() => {
  /**
   * @typedef {{ rule: "prefer"|"avoid"|"never", start: string, end: string }} Protected
   * @typedef {{ meetings: ?("consolidate"|"spread"), lunch: ?Protected, focus: ?Protected,
   *   no_meeting_day: ?{ rule: "prefer"|"avoid"|"never", day: string }, buffer_minutes: ?number,
   *   max_meetings_per_day: ?number, video: ?("google_meet"|"zoom"|"microsoft_teams"|"none") }} Scheduling
   * @typedef {{ timezone?: string, working_hours?: { start: string, end: string }, scheduling?: ?Scheduling }} SchedulePrefs
   * @typedef {{ handle: string, label: string, quote: string }} NoticedSource
   * @typedef {{ id: string, kind: string, statement: string, sources: NoticedSource[], at: string, prefs?: SchedulePrefs }} Noticed
   * @typedef {{ role: string, looks_after: string, priorities: string[], deals_with: string, work_with: string }} AboutYou
   * @typedef {{ name: string, does: string, website: string, customers: string, suppliers: string, who: string, projects: string, sales: string }} Company
   * @typedef {{ welcome_thread: ?string, discovery: "running"|"done"|"none", company_due?: boolean }} OnboardingState
   * @typedef {"about"|"company"|"work"} Screen
   */

  /** How often a screen asks for new proposals while Magnus reads. */
  const NOTICED_POLL_MS = 4000;
  /** The most priorities About you takes. */
  const MAX_PRIORITIES = 3;
  const READING = "Magnus is reading your connected apps. What it finds appears here.";
  /** Where each screen's answers go, and who sees them. */
  const WHERE = {
    about: "Only you see these, and Magnus when it works for you.",
    company: "Everyone in the company sees this, and Magnus uses it for all of them.",
    work: "Only you see these; Magnus follows them when it books or proposes meetings.",
  };
  /** The noticed kinds each screen lists. */
  const KINDS = {
    about: ["role", "responsibility", "priority", "contact", "preference", "style", "other"],
    company: ["company_name", "company_does", "company_website", "company_customers", "company_suppliers", "company_who", "company_projects", "company_sales"],
    work: ["schedule", "working_pattern"],
  };
  /** The field a proposal of each kind fills when edited. */
  /** @type {Record<string, string>} */
  const FIELD = {
    role: "role", responsibility: "looks_after", priority: "priorities", contact: "deals_with", preference: "work_with", style: "work_with", other: "work_with",
    company_name: "name", company_does: "does", company_website: "website", company_customers: "customers", company_suppliers: "suppliers", company_who: "who", company_projects: "projects", company_sales: "sales",
    schedule: "schedule",
  };
  /** Each screen's fields: name, label, an example, and whether it takes a paragraph. */
  const ABOUT = [
    ["role", "Your role", "Head of purchasing at Acme", false],
    ["looks_after", "What you look after", "The work and decisions you own", true],
    ["priorities", "Your priorities right now", "Up to three", false],
    ["deals_with", "Who you deal with most", "Colleagues, departments, customers and suppliers", true],
    ["work_with", "How Magnus should work with you", "Short replies. Draft mail for me to send; never send to customers without asking.", true],
  ];
  const COMPANY = [
    ["name", "Company name", "Acme", false],
    ["does", "What it does and sells", "What the company makes, sells or provides", true],
    ["website", "Website", "acme.example", false],
    ["customers", "Main customers", "Who buys from you", true],
    ["suppliers", "Main suppliers or partners", "Who you buy from or work with", true],
    ["who", "Who handles what", "Ana: invoices and payments; Lee: purchasing", true],
    ["projects", "Active projects and how they are going", "Spring range launch: on track", true],
    ["sales", "How sales are going", "About 1,200 orders a month, up since September", true],
  ];
  const SALES_VISIBILITY = [["admins", "Owners and admins only"], ["everyone", "Everyone in the company"]];
  const RULES = [["", "No rule"], ["prefer", "Prefer free"], ["avoid", "Avoid meetings"], ["never", "Never book"]];
  const DAYS = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
  /** Microsoft's meeting app, named once. */
  const MS_MEETINGS = "Microsoft Teams";
  const VIDEO = [["", "No default"], ["google_meet", "Google Meet"], ["zoom", "Zoom"], ["microsoft_teams", MS_MEETINGS], ["none", "None"]];
  const RULE_WORDS = { prefer: "prefer free", avoid: "avoid meetings", never: "never book" };
  /** @type {Record<string, string>} */
  const VIDEO_WORDS = { google_meet: "Google Meet", zoom: "Zoom", microsoft_teams: MS_MEETINGS, none: "no video tool" };

  const state = {
    /** @type {Noticed[]} */ noticed: [],
    /** @type {?AboutYou} */ about: null,
    /** @type {?Company} */ company: null,
    discovery: "none", companyDue: false, tz: "",
    /** What the person has typed on each screen, kept across redraws. @type {Record<Screen, Record<string, string>>} */
    draft: { about: {}, company: {}, work: {} },
    /** The proposals edited into a screen's fields, answered by its Save. @type {Record<Screen, string[]>} */
    edited: { about: [], company: [], work: [] },
    /** The screen last drawn, so a redraw keeps what was typed on it. @type {?Screen} */
    shown: null,
    polling: false,
  };

  const cap = (/** @type {string} */ s) => s.charAt(0).toUpperCase() + s.slice(1);
  const isCompany = (/** @type {Noticed} */ n) => n.kind.startsWith("company_");
  function syncNoticed() {
    if (typeof App !== "undefined" && App) {
      App.noticedCount = state.noticed.length;
      if (typeof sidebar === "function") sidebar();
    }
  }

  /** Everything the screens show, asked once as the flow opens. @param {{ tz: string }} o */
  async function load(o) {
    state.tz = o.tz;
    state.draft = { about: {}, company: {}, work: {} };
    state.edited = { about: [], company: [], work: [] };
    state.shown = null;
    const s = await Server.onboarding.state().catch(() => null);
    state.discovery = s?.discovery || "none";
    state.companyDue = !!s?.company_due;
    const [about, company, noticed] = await Promise.all([
      Server.onboarding.about().catch(() => null),
      state.companyDue ? Server.onboarding.company().catch(() => null) : null,
      Server.onboarding.noticed().then((/** @type {any} */ r) => r?.noticed || []).catch(() => []),
    ]);
    state.about = about;
    state.company = company;
    state.noticed = noticed;
    syncNoticed();
  }

  /** Whether the person is an admin or owner and the company context is empty. */
  const companyDue = () => state.companyDue;

  /** The open proposals a screen lists: those not edited into its fields. @param {Screen} k */
  const open = k => state.noticed.filter(n => KINDS[k].includes(n.kind) && !state.edited[k].includes(n.id));

  /** What a screen shows, so it is drawn again only when that changed. @param {Screen} k */
  const signature = k => JSON.stringify([state.discovery, open(k).map(n => n.id), state.edited[k]]);

  /** One proposal: the statement, its quotes, Keep, Edit (in the flow) and Wrong. @param {Noticed} n @param {boolean} [edit] */
  function row(n, edit = false) {
    const quotes = (n.sources || []).map(s => `<li><span class="small muted">${esc(s.label)}</span><q>${esc(s.quote)}</q></li>`).join("");
    const head = n.kind === "schedule" ? `Magnus noticed from your calendar: ${n.statement}` : n.statement;
    return `<li class="you-noticed" data-noticed="${esc(n.id)}"><div class="onb-row-text"><strong>${esc(head)}</strong>
      <span class="small muted">${n.kind ? `${esc(n.kind.replace(/_/g, " "))} · ` : ""}${esc(when(n.at))}</span></div>
      ${quotes ? `<ul class="you-quotes">${quotes}</ul>` : ""}
      <div class="you-acts"><button type="button" class="primary" data-noticed-act="keep">Keep</button>${edit ? `<button type="button" data-noticed-act="edit">Edit</button>` : ""}<button type="button" data-noticed-act="wrong">Wrong</button></div></li>`;
  }

  /**
   * Keep a proposal where typing it would have gone: a company field into
   * the company document, a schedule into the preferences, any other fact
   * into memory. Answers what the server said: a fact's `{ fact }`.
   * @param {Noticed} n @returns {Promise<any>}
   */
  async function keep(n) {
    /** @type {any} */
    let r = null;
    if (isCompany(n)) state.company = await Server.onboarding.setCompany({ [FIELD[n.kind]]: n.statement, kept: [n.id] });
    else if (n.kind === "schedule") {
      r = await Server.onboarding.keep(n.id, { prefs: n.prefs || {} });
      if (r?.prefs) App.prefs = r.prefs;
    } else r = await Server.onboarding.keep(n.id, {});
    state.noticed = state.noticed.filter(x => x.id !== n.id);
    syncNoticed();
    return r;
  }

  /** @param {Noticed} n */
  async function wrong(n) {
    await Server.onboarding.wrong(n.id);
    state.noticed = state.noticed.filter(x => x.id !== n.id);
    syncNoticed();
  }

  /** The fields a screen hides: those an open proposal is shown for. @param {Screen} k */
  const covered = k => new Set(open(k).map(n => FIELD[n.kind]));

  /** A field's value: what was typed, else what is saved. @param {Screen} k @param {string} name @param {string} saved */
  const val = (k, name, saved) => state.draft[k][name] ?? saved ?? "";

  /** A text field. @param {Screen} k @param {string} name @param {string} label @param {string} hint @param {boolean} long @param {string} saved */
  function field(k, name, label, hint, long, saved) {
    const id = `onb-${name}`, v = esc(val(k, name, saved));
    const input = long ? `<textarea id="${id}" data-ctx-field="${name}" rows="2" placeholder="${esc(hint)}">${v}</textarea>`
      : `<input type="text" id="${id}" data-ctx-field="${name}" placeholder="${esc(hint)}" value="${v}">`;
    return `<label for="${id}">${esc(label)}</label>${input}`;
  }

  /** @param {string} name @param {string[][]} options @param {string} v @param {string} label */
  const select = (name, options, v, label) => `<select data-ctx-field="${name}" aria-label="${esc(label)}">${options.map(([o, t]) => `<option value="${esc(o)}"${o === v ? " selected" : ""}>${esc(t)}</option>`).join("")}</select>`;

  /** The proposals, then the reading line while Magnus reads. @param {Screen} k */
  function evidence(k) {
    const list = open(k);
    const rows = list.length ? `<h2 class="onb-group">Magnus noticed from your apps</h2><ul class="onb-list">${list.map(n => row(n, true)).join("")}</ul>` : "";
    const reading = state.discovery === "running" ? `<p class="onb-wait">${icon("sparkles")}<span>${esc(READING)}</span></p>` : "";
    return `${rows}${reading}`;
  }

  function aboutBody() {
    const a = state.about || { role: "", looks_after: "", priorities: [], deals_with: "", work_with: "" };
    const hide = covered("about");
    const fields = ABOUT.filter(([name]) => !hide.has(name)).map(([name, label, hint, long]) => {
      if (name !== "priorities") return field("about", /** @type {string} */ (name), /** @type {string} */ (label), /** @type {string} */ (hint), !!long, /** @type {any} */ (a)[/** @type {string} */ (name)]);
      const lines = Array.from({ length: MAX_PRIORITIES }, (_, i) => `<input type="text" data-ctx-field="priority-${i}" aria-label="Priority ${i + 1}" value="${esc(val("about", `priority-${i}`, a.priorities?.[i] || ""))}">`).join("");
      return `<label for="onb-priority">${esc(/** @type {string} */ (label))}</label><div class="onb-lines" id="onb-priority">${lines}</div>`;
    }).join("");
    return `${evidence("about")}<div class="onb-form">${fields}</div><p class="onb-privacy">${icon("shield")}<span>${esc(WHERE.about)}</span></p>`;
  }

  function companyBody() {
    const c = /** @type {any} */ (state.company || { name: "", does: "", website: "", customers: "", suppliers: "", who: "", projects: "", sales: "", sales_visibility: "admins" });
    const hide = covered("company");
    const fields = COMPANY.filter(([name]) => !hide.has(name)).map(([name, label, hint, long]) => field("company", /** @type {string} */ (name), /** @type {string} */ (label), /** @type {string} */ (hint), !!long, c[/** @type {string} */ (name)])).join("");
    const vis = val("company", "sales_visibility", c.sales_visibility || "admins");
    const visRow = `<label>Who sees sales figures</label>${select("sales_visibility", SALES_VISIBILITY, vis, "Who sees sales figures")}`;
    return `${evidence("company")}<div class="onb-form">${fields}${visRow}</div><p class="onb-privacy">${icon("shield")}<span>${esc(WHERE.company)}</span></p>`;
  }

  /** A protected time: its rule and its window. @param {string} name @param {string} label @param {?Protected} saved @param {string[]} dflt */
  function protectedTime(name, label, saved, dflt) {
    const d = state.draft.work;
    return `<label>${esc(label)}</label><div class="onb-range">${select(`${name}_rule`, RULES, d[`${name}_rule`] ?? saved?.rule ?? "", `${label} rule`)}
      <input type="time" data-ctx-field="${name}_start" aria-label="${esc(label)} from" value="${esc(d[`${name}_start`] ?? saved?.start ?? dflt[0])}"><span class="muted">to</span>
      <input type="time" data-ctx-field="${name}_end" aria-label="${esc(label)} to" value="${esc(d[`${name}_end`] ?? saved?.end ?? dflt[1])}"></div>`;
  }

  function workBody() {
    const p = App.prefs || {}, s = /** @type {?Scheduling} */ (p.scheduling) || null, d = state.draft.work;
    const wh = p.working_hours || { start: "09:00", end: "17:00" };
    const tz = d.timezone ?? state.tz;
    const zones = Array.from(new Set([tz, deviceTimezone(), ...COMMON_TIMEZONES]));
    const form = covered("work").has("schedule") ? "" : `<div class="onb-form">
      <label for="onb-tz">Time zone</label>
      <select id="onb-tz" data-ctx-field="timezone">${zones.map(z => `<option value="${esc(z)}"${z === tz ? " selected" : ""}>${esc(z)}</option>`).join("")}</select>
      <label for="onb-start">Working hours</label>
      <div class="onb-range"><input type="time" id="onb-start" data-ctx-field="start" value="${esc(d.start ?? wh.start ?? "09:00")}"><span class="muted">to</span><input type="time" aria-label="Working hours end" data-ctx-field="end" value="${esc(d.end ?? wh.end ?? "17:00")}"></div>
      <label>Meetings</label>${select("meetings", [["", "No preference"], ["consolidate", "Consolidate onto busier days"], ["spread", "Spread them out"]], d.meetings ?? s?.meetings ?? "", "Meetings")}
      ${protectedTime("lunch", "Lunch", s?.lunch || null, ["12:00", "13:00"])}
      ${protectedTime("focus", "Focus time", s?.focus || null, ["09:00", "11:00"])}
      <label>No-meeting day</label><div class="onb-range">${select("nmd_rule", RULES, d.nmd_rule ?? s?.no_meeting_day?.rule ?? "", "No-meeting day rule")}${select("nmd_day", DAYS.map(x => [x, cap(x)]), d.nmd_day ?? s?.no_meeting_day?.day ?? "friday", "No-meeting day")}</div>
      <label for="onb-buffer">Minutes between meetings</label><input type="number" id="onb-buffer" min="0" max="120" data-ctx-field="buffer" value="${esc(d.buffer ?? (s?.buffer_minutes ?? ""))}">
      <label for="onb-cap">Most meetings in a day</label><input type="number" id="onb-cap" min="1" max="20" data-ctx-field="cap" value="${esc(d.cap ?? (s?.max_meetings_per_day ?? ""))}">
      <label>Video meetings</label>${select("video", VIDEO, d.video ?? s?.video ?? "", "Video meetings")}
      <p class="small muted">Schedules, morning briefings and quiet hours follow this time zone. Morning briefings run at the start of your working hours.</p>
    </div>`;
    return `${evidence("work")}${form}<p class="onb-privacy">${icon("shield")}<span>${esc(WHERE.work)}</span></p>`;
  }

  /** A screen's content, keeping what was typed on it. @param {Screen} k @param {HTMLElement} d */
  function body(k, d) {
    if (state.shown === k) capture(k, d);
    state.shown = k;
    return k === "about" ? aboutBody() : k === "company" ? companyBody() : workBody();
  }

  /** The names of a screen's fields as drawn. @param {Screen} k */
  function names(k) {
    if (k === "about") return [...ABOUT.map(f => /** @type {string} */ (f[0])).filter(n => n !== "priorities"), ...Array.from({ length: MAX_PRIORITIES }, (_, i) => `priority-${i}`)];
    if (k === "company") return [...COMPANY.map(f => /** @type {string} */ (f[0])), "sales_visibility"];
    return ["timezone", "start", "end", "meetings", "lunch_rule", "lunch_start", "lunch_end", "focus_rule", "focus_start", "focus_end", "nmd_rule", "nmd_day", "buffer", "cap", "video"];
  }

  /** Read what is typed on the screen into its draft. @param {Screen} k @param {HTMLElement} d */
  function capture(k, d) {
    for (const n of names(k)) {
      const el = /** @type {?HTMLInputElement} */ ($(`[data-ctx-field="${n}"]`, d));
      if (el) state.draft[k][n] = el.value;
    }
  }

  /** Put an edited proposal into its field. @param {Screen} k @param {Noticed} n */
  function edit(k, n) {
    const f = FIELD[n.kind], d = state.draft[k];
    if (f === "schedule") {
      const p = n.prefs || {}, s = p.scheduling || null;
      Object.assign(d, {
        ...(p.timezone ? { timezone: p.timezone } : {}),
        ...(p.working_hours ? { start: p.working_hours.start, end: p.working_hours.end } : {}),
        ...(s ? {
          meetings: s.meetings || "", buffer: s.buffer_minutes == null ? "" : String(s.buffer_minutes), cap: s.max_meetings_per_day == null ? "" : String(s.max_meetings_per_day), video: s.video || "",
          lunch_rule: s.lunch?.rule || "", ...(s.lunch ? { lunch_start: s.lunch.start, lunch_end: s.lunch.end } : {}),
          focus_rule: s.focus?.rule || "", ...(s.focus ? { focus_start: s.focus.start, focus_end: s.focus.end } : {}),
          nmd_rule: s.no_meeting_day?.rule || "", ...(s.no_meeting_day ? { nmd_day: s.no_meeting_day.day } : {}),
        } : {}),
      });
    } else if (f === "priorities") {
      const saved = state.about?.priorities || [];
      const i = Array.from({ length: MAX_PRIORITIES }, (_, j) => j).find(j => !(d[`priority-${j}`] ?? saved[j] ?? "").trim());
      d[`priority-${i ?? MAX_PRIORITIES - 1}`] = n.statement;
    } else d[f] = n.statement;
    state.edited[k].push(n.id);
  }

  /** What changed on About you or Your company, with the proposals edited into it. @param {"about"|"company"} k */
  function changes(k) {
    const d = state.draft[k], body = /** @type {Record<string, any>} */ ({});
    if (k === "about") {
      const a = state.about || { role: "", looks_after: "", priorities: [], deals_with: "", work_with: "" };
      for (const n of ["role", "looks_after", "deals_with", "work_with"]) if (n in d && d[n].trim() !== (/** @type {any} */ (a)[n] || "")) body[n] = d[n].trim();
      const lines = Array.from({ length: MAX_PRIORITIES }, (_, i) => d[`priority-${i}`] ?? a.priorities?.[i] ?? "").map(s => s.trim()).filter(Boolean);
      if (JSON.stringify(lines) !== JSON.stringify(a.priorities || [])) body.priorities = lines;
    } else {
      const c = /** @type {any} */ (state.company || { name: "", does: "", website: "", customers: "", suppliers: "", who: "", projects: "", sales: "", sales_visibility: "admins" });
      for (const [n] of COMPANY) if (n in d && d[n].trim() !== (c[n] || "")) body[n] = d[n].trim();
      const savedVis = c.sales_visibility || "admins";
      if (d.sales_visibility && d.sales_visibility !== savedVis) body.sales_visibility = d.sales_visibility;
    }
    if (state.edited[k].length) body.kept = state.edited[k].slice();
    return body;
  }

  /** The time a protected window keeps, or none without a rule. @param {Record<string, string>} d @param {string} n @returns {?Protected} */
  const guard = (d, n) => (d[`${n}_rule`] ? { rule: /** @type {any} */ (d[`${n}_rule`]), start: d[`${n}_start`], end: d[`${n}_end`] } : null);
  const num = (/** @type {string|undefined} */ s) => (s && s.trim() !== "" ? Number(s) : null);

  /** How you work's form as preferences. @returns {SchedulePrefs} */
  function workPrefs() {
    const d = state.draft.work;
    /** @type {Scheduling} */
    const s = {
      meetings: /** @type {any} */ (d.meetings || null), lunch: guard(d, "lunch"), focus: guard(d, "focus"),
      no_meeting_day: d.nmd_rule ? { rule: /** @type {any} */ (d.nmd_rule), day: d.nmd_day || "friday" } : null,
      buffer_minutes: num(d.buffer), max_meetings_per_day: num(d.cap), video: /** @type {any} */ (d.video || null),
    };
    const any = Object.values(s).some(v => v !== null);
    return { timezone: d.timezone || state.tz, working_hours: { start: d.start || "09:00", end: d.end || "17:00" }, scheduling: any ? s : null };
  }

  /** Save a screen; true when it may move on. @param {Screen} k @param {HTMLElement} d */
  async function save(k, d) {
    capture(k, d);
    try {
      if (k === "work") {
        if (!covered("work").has("schedule") || state.edited.work.length) {
          const prefs = workPrefs(), id = state.edited.work[0];
          if (id) { const r = await Server.onboarding.keep(id, { prefs }); App.prefs = r?.prefs || { ...App.prefs, ...prefs }; }
          else App.prefs = await Server.preferences.set(prefs);
          state.tz = prefs.timezone || state.tz;
          state.noticed = state.noticed.filter(n => !state.edited.work.includes(n.id));
          state.edited.work = [];
          syncNoticed();
          toast("Saved.");
        }
        return true;
      }
      const body = changes(k);
      if (!Object.keys(body).length) return true;
      if (k === "about") state.about = await Server.onboarding.setAbout(body);
      else state.company = await Server.onboarding.setCompany(body);
      state.noticed = state.noticed.filter(n => !state.edited[k].includes(n.id));
      state.draft[k] = {};
      state.edited[k] = [];
      syncNoticed();
      toast("Saved.");
      return true;
    } catch (err) { toast(/** @type {Error} */ (err).message); return false; }
  }

  /**
   * A click on a context screen's proposal; true when it was one.
   * @param {Event} e @param {Screen} k @param {HTMLElement} d @param {() => void} redraw
   */
  async function click(e, k, d, redraw) {
    const b = /** @type {?HTMLButtonElement} */ (/** @type {HTMLElement} */ (e.target).closest("button[data-noticed-act]"));
    if (!b) return false;
    const n = state.noticed.find(x => x.id === b.closest("[data-noticed]")?.getAttribute("data-noticed"));
    if (!n) return true;
    capture(k, d);
    b.disabled = true;
    try {
      if (b.dataset.noticedAct === "keep") { await keep(n); toast("Kept."); }
      else if (b.dataset.noticedAct === "wrong") { await wrong(n); toast("Marked wrong."); }
      else edit(k, n);
      if (n.kind !== "schedule" && !isCompany(n) && b.dataset.noticedAct === "keep") state.about = await Server.onboarding.about().catch(() => state.about);
    } catch (err) { toast(/** @type {Error} */ (err).message); }
    redraw();
    return true;
  }

  /**
   * While Magnus reads and `on()` holds, ask for its proposals again every
   * NOTICED_POLL_MS and redraw when something changed.
   * @param {() => boolean} on @param {() => void} changed
   */
  function poll(on, changed) {
    if (state.polling || state.discovery !== "running") return;
    state.polling = true;
    const next = () => setTimeout(async () => {
      if (!on()) { state.polling = false; return; }
      const [s, r] = await Promise.all([Server.onboarding.state().catch(() => null), Server.onboarding.noticed().catch(() => null)]);
      if (s?.discovery) state.discovery = s.discovery;
      if (Array.isArray(r?.noticed)) { state.noticed = r.noticed; syncNoticed(); }
      changed();
      if (state.discovery === "running" && on()) next(); else state.polling = false;
    }, NOTICED_POLL_MS);
    next();
  }

  /** A short line for a scheduling preference, or "" without one. @param {?Scheduling} s */
  function scheduleLine(s) {
    if (!s) return "";
    const rule = (/** @type {string} */ r) => /** @type {Record<string, string>} */ (RULE_WORDS)[r] || r;
    return [
      s.meetings === "consolidate" ? "Meetings consolidated onto busier days" : s.meetings === "spread" ? "Meetings spread out" : "",
      s.lunch ? `Lunch ${s.lunch.start}–${s.lunch.end} (${rule(s.lunch.rule)})` : "",
      s.focus ? `Focus ${s.focus.start}–${s.focus.end} (${rule(s.focus.rule)})` : "",
      s.no_meeting_day ? `No meetings on ${cap(s.no_meeting_day.day)} (${rule(s.no_meeting_day.rule)})` : "",
      s.buffer_minutes != null ? `${s.buffer_minutes} min between meetings` : "",
      s.max_meetings_per_day != null ? `At most ${s.max_meetings_per_day} meetings a day` : "",
      s.video ? cap(VIDEO_WORDS[s.video] || s.video) : "",
    ].filter(Boolean).join(" · ");
  }

  /** Mount the post-onboarding Company editor inside Admin › Company, sharing the onboarding form and store. @param {HTMLElement} el */
  async function mountCompany(el) {
    state.draft.company = {};
    state.edited.company = [];
    state.shown = null;
    const [s, company, noticed] = await Promise.all([
      Server.onboarding.state().catch(() => null),
      Server.onboarding.company().catch(() => null),
      Server.onboarding.noticed().then((/** @type {any} */ r) => r?.noticed || []).catch(() => []),
    ]);
    state.discovery = s?.discovery || "none";
    state.company = company;
    state.noticed = noticed;
    syncNoticed();
    const redraw = () => {
      paint(el, `<h2>Company</h2><p class="small muted">What the company does, who it works with and who handles what, shared across the organisation.</p>
        ${body("company", el)}
        <div class="row"><button type="button" class="primary" data-ctx-save>Save changes</button></div>`);
    };
    el.onclick = async e => {
      const t = /** @type {HTMLElement} */ (e.target);
      if (t.closest("[data-ctx-save]")) {
        const btn = /** @type {HTMLButtonElement} */ (t.closest("[data-ctx-save]"));
        btn.disabled = true;
        await save("company", el);
        redraw();
        return;
      }
      await click(e, "company", el, redraw);
    };
    redraw();
    poll(() => !!el.isConnected, redraw);
  }

  return { load, companyDue, signature, body, save, click, poll, row, keep, wrong, scheduleLine, mountCompany, NOTICED_POLL_MS, READING };
})();
