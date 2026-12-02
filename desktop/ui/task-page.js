// A task's page (#/task/{id}): every task opens here, with or without a
// conversation (decisions/2026-12-01-tasks-are-a-page-with-their-steps-shown.md).
// Everything shows at once, in plain words: where it stands and what it
// waits on, its live line while it works, a box to steer it, its result with
// how it was checked, every step it took (the technical input and result of
// each under Details), its plan (which the person may edit while it runs) and
// the request. One with a conversation links back to it. Once it has ended,
// the box starts it again with the request as the person changes it.
"use strict";

const TaskPage = (() => {
  /** The longest steer or request the server takes (compose::MAX_TEXT). */
  const MAX_TEXT_CHARS = 4000;
  /** The longest reason a failed step shows; the whole result is under Details. */
  const MAX_REASON_CHARS = 240;
  /** A plan step's status, as the person reads it and picks it. */
  const PLAN_SAID = /** @type {Record<string, string>} */ ({ pending: "Up next", active: "Working on it", done: "Done", dropped: "Dropped" });
  /** How a step went, as a mark and in words. */
  const STEP_MARK = /** @type {Record<string, string>} */ ({ done: "✓", failed: "✗", running: "…", stopped: "–" });
  const STEP_SAID = /** @type {Record<string, string>} */ ({ done: "Done", failed: "Didn't work", running: "Working on it", stopped: "Stopped" });
  /** What a safety check decided about a step; anything else refused it. */
  const CHECK_SAID = /** @type {Record<string, string>} */ ({ allow: "Allowed", dedupe: "Allowed", ask: "Needed your approval" });

  /** What the open page holds: its task, its steps, the plan being edited, the live text. */
  const S = { id: "", task: /** @type {any} */ (null), timeline: /** @type {any} */ (null), seen: "", editing: /** @type {any} */ (null), live: /** @type {any} */ (null), liveText: "", mode: "" };

  const ended = (/** @type {any} */ t) => ENDED.includes(t.status);
  const canResume = (/** @type {any} */ t) => t.status === "suspended" && !t.waiting_item;

  /** @param {any} t */
  function headHtml(t) {
    const pill = standing(t)[1] || chip(t.status);
    const why = t.waiting_on ? `<span class="muted">${esc(WAITING[t.waiting_on] || "")}</span>` : t.status === "running" && t.status_line ? statusLineSlot(t, "muted") : "";
    const acts = [
      t.status === "running" ? `<button type="button" data-tp-act="pause">Pause</button>` : "",
      canResume(t) ? `<button type="button" class="primary" data-tp-act="resume">Resume</button>` : "",
      !ended(t) ? `<button type="button" data-tp-act="stop">Stop</button>` : trashButton(t.task_id, "Delete task", t.thread ? `#/chat/${enc(t.thread)}` : "#/home"),
    ].join("");
    const backHref = t.thread ? `#/chat/${enc(t.thread)}` : "#/home";
    const backLabel = t.thread ? "← Back to chat" : "← Home";
    const sideBtn = `<a class="button" href="#/task/${enc(t.task_id)}" data-open="task:${esc(t.task_id)}">Open in side panel</a>`;
    return `<a class="small tp-back" href="${backHref}" data-tp-conversation>${backLabel}</a>
      <h1 class="tp-title">${esc(t.title || t.text)}</h1>
      <div class="row small tp-state">${pill}${why}</div>
      <div class="row tp-acts">${acts}${sideBtn}${moveControl(t.task_id, t.project, App.projects)}</div>`;
  }

  /** What it waits on from the person (the same cards as everywhere), the apps it asked for, and its sub-agents. @param {any} t */
  function waitingHtml(t) {
    const items = (App.inbox || []).filter((/** @type {any} */ i) => i.task_id === t.task_id && i.status === "open");
    const offers = (t.app_offers || []).filter((/** @type {any} */ o) => o.state !== "connected");
    const helpers = t.sub_agents?.length ? subAgentsCard({ id: `s:${t.task_id}`, kind: "sub_agents", task_id: t.task_id, from_run: t.run_id, agents: t.sub_agents, at: t.created_at }, { composed: [] }) : "";
    return items.map((/** @type {any} */ i) => card(i, [])).join("") + offers.map(appOfferCard).join("") + helpers;
  }

  /** @param {any} u @param {number} i @param {number} n */
  function unitEditor(u, i, n) {
    return `<li class="tp-unit" data-i="${i}">
      <textarea rows="2" data-unit="goal" aria-label="Step ${i + 1}">${esc(u.goal || "")}</textarea>
      <input data-unit="done_when" value="${esc(u.done_when || "")}" placeholder="Done when… (optional)" aria-label="Step ${i + 1} is done when">
      <div class="row small">
        <select data-unit="status" aria-label="Step ${i + 1} status">${Object.entries(PLAN_SAID).map(([s, said]) => `<option value="${s}"${(u.status || "pending") === s ? " selected" : ""}>${said}</option>`).join("")}</select>
        <button type="button" class="link small" data-tp-unit="up"${i ? "" : " disabled"}>Move up</button>
        <button type="button" class="link small" data-tp-unit="down"${i < n - 1 ? "" : " disabled"}>Move down</button>
        <button type="button" class="link small" data-tp-unit="remove">Remove</button>
      </div></li>`;
  }

  /** A plan step's status, its chip and its words: once the task has ended nothing is still in progress or to come. @param {any} u @param {any} t */
  function planStatus(u, t) {
    const s = u.status || "pending";
    if (ended(t) && (s === "active" || s === "pending")) return ["not-done", "", "Not done"];
    return [s, { done: "ok", active: "run" }[s] || "", PLAN_SAID[s] || s];
  }

  /** The plan as a numbered checklist. @param {any} t */
  function planList(t) {
    const units = t.plan?.units || [];
    if (!units.length) return `<p class="empty">${ended(t) ? "This task did not use a multi-step plan." : "No future steps planned yet. Magnus creates a plan for longer work, or you can add steps."}</p>`;
    return `<ol class="tp-plan">${units.map((/** @type {any} */ u) => {
      const [state, cls, said] = planStatus(u, t);
      return `<li data-unit-status="${esc(state)}"><div class="tp-plan-goal">${esc(u.goal)}${u.done_when ? `<div class="small muted">Done when ${esc(u.done_when)}</div>` : ""}</div><span class="chip ${cls}">${esc(said)}</span></li>`;
    }).join("")}</ol>`;
  }

  /** The plan, read or, while the person edits it, as a form. @param {any} t */
  function planHtml(t) {
    if (S.editing) {
      const units = S.editing.units;
      return `<h2>Plan &amp; future steps</h2>
        <ol class="tp-units">${units.map((/** @type {any} */ u, /** @type {number} */ i) => unitEditor(u, i, units.length)).join("")}</ol>
        <div class="row"><button type="button" data-tp-unit="add">Add a step</button></div>
        <p class="small muted">Magnus follows your plan from its next step and keeps it up to date as it works.</p>
        <div class="row"><button type="button" class="primary" data-tp-act="save-plan">Save plan</button><button type="button" data-tp-act="cancel-plan">Cancel</button></div>`;
    }
    const edit = ended(t) ? "" : `<button type="button" class="link small" data-tp-act="edit-plan">${t.plan?.units?.length ? "Edit plan" : "Add a plan"}</button>`;
    return `<div class="spread"><h2>${ended(t) ? "Plan" : "Plan &amp; future steps"}</h2>${edit}</div>${planList(t)}`;
  }

  /** What it delivered, its files, how it was checked and the person's verdict. @param {any} t */
  function resultHtml(t) {
    const view = deliverable(t), files = latestOutputs(t);
    if (!view.length && !files.length && !ended(t)) return "";
    const key = `task:${t.task_id}`, reading = typeof voice !== "undefined" && voice.entry === key;
    const listen = t.spoken && App.canReadAloud ? `<button type="button" class="link small" data-act="${reading ? "hush" : "speak"}" data-voice-entry="${esc(key)}">${reading ? "Stop reading" : "Read aloud"}</button>` : "";
    const acts = view.length ? `<div class="row small tp-result-acts"><button type="button" class="link small" data-tp-act="copy">Copy</button><button type="button" class="link small" data-tp-act="download">Download</button><button type="button" class="link small" data-tp-act="full-screen">Full screen</button>${listen}</div>` : "";
    return `<div class="spread"><h2>Result</h2>${acts}</div>
      ${view.length ? `<iframe class="composed" sandbox="allow-same-origin" title="The result" data-tp-result></iframe>` : `<p class="empty">No result.</p>`}
      ${t.outcome_view && t.summary ? `<h3>Summary</h3><p data-summary>${esc(t.summary)}</p>` : ""}
      ${files.length ? `<div class="frows">${files.map((/** @type {any} */ f) => fileRow(f, t.project)).join("")}</div>` : ""}
      ${evidenceSection(t)}
      ${ended(t) ? verdictBar(t.task_id, t.verdict) : ""}`;
  }

  /** How one action went: from its result, or, with none yet, whether the task still runs. @param {any} c @param {any} t */
  function callState(c, t) {
    if (c.result !== null && c.result !== undefined) return c.is_error ? "failed" : "done";
    return ended(t) ? "stopped" : "running";
  }

  /** Why an action did not work, in its own first words. @param {any} c */
  function reason(c) {
    const line = String(c.result || "").split("\n").map(s => s.trim()).find(Boolean) || "";
    return line.length > MAX_REASON_CHARS ? `${line.slice(0, MAX_REASON_CHARS)}…` : line;
  }

  /** One action: what it did in plain words and how it went, with its technical input and result under Details. @param {any} c @param {any} t */
  function callHtml(c, t) {
    const state = callState(c, t), decisions = c.decisions || [];
    const refused = decisions.some((/** @type {any} */ d) => !CHECK_SAID[d.outcome]);
    const asked = decisions.some((/** @type {any} */ d) => d.outcome === "ask");
    const flag = refused ? `<span class="chip bad">Refused</span>` : asked ? `<span class="chip warn">Needed your approval</span>` : "";
    const why = state === "failed" && reason(c) ? `<p class="small tp-why">${esc(reason(c))}</p>` : "";
    const checks = decisions.map((/** @type {any} */ d) => `${esc(d.stage)}: ${esc(CHECK_SAID[d.outcome] || "Refused")} (${esc(d.outcome)})`).join(" · ");
    const hasResult = c.result !== null && c.result !== undefined;
    const details = `<details class="tp-detail"><summary class="small">Details</summary>
      <p class="small muted">Tool <span class="mono">${esc(c.tool)}</span>${c.issuer && c.issuer !== "model" ? `, started by ${esc(c.issuer)}` : ""}${checks ? ` · Checks: ${checks}` : ""}</p>
      <div class="small muted">Input</div>${fieldValue(c.input)}
      ${hasResult ? `<div class="small muted">Result${c.is_error ? " (it did not work)" : ""}</div><pre>${esc(c.result)}</pre>` : ""}</details>`;
    return `<li class="tp-did" data-step-state="${state}"><span class="tp-mark" title="${esc(STEP_SAID[state])}">${STEP_MARK[state]}</span><div class="tp-did-body"><span>${esc(c.doing || c.tool)}</span> ${flag}${why}${details}</div></li>`;
  }

  /** Every step it took, each turn's words and actions, and the notes Magnus was given while it worked. @param {any} t @param {any} tl */
  function stepsHtml(t, tl) {
    if (!tl) return `<h2>Steps</h2><p class="empty">Reading its steps…</p>`;
    const steps = (tl.steps || []).filter((/** @type {any} */ s) => s.calls.length || String(s.text || "").trim());
    const list = steps.map((/** @type {any} */ s) => `<li class="step" data-step="${esc(s.step)}">
      ${String(s.text || "").trim() ? `<p class="tp-said">${esc(s.text)}</p>` : ""}
      ${s.calls.length ? `<ul class="tp-did-list">${s.calls.map((/** @type {any} */ c) => callHtml(c, t)).join("")}</ul>` : ""}</li>`).join("");
    const notes = (tl.notices || []).map((/** @type {any} */ n) => `<li>${esc(n.text)}</li>`).join("");
    return `<h2>Steps</h2>${list ? `<ol class="tp-steps">${list}</ol>` : `<p class="empty">${ended(t) ? "It took no steps." : "No steps yet."}</p>`}
      ${notes ? `<h3>Notes Magnus was given</h3><ul class="small muted tp-notes">${notes}</ul>` : ""}`;
  }

  /** What was asked, with its files, what it cost and what ran it. @param {any} t */
  function requestHtml(t) {
    const cost = Number.isFinite(t.usage?.cost_usd) ? `<p class="small muted" data-cost>Cost: $${t.usage.cost_usd.toFixed(2)}</p>` : "";
    const ran = [t.model?.name ? `Model: ${t.model.name}` : "", Number.isFinite(t.usage?.model_calls) ? `${t.usage.model_calls} model calls` : "", Number.isFinite(t.usage?.actions) ? `${t.usage.actions} actions` : ""].filter(Boolean);
    return `<h2>Request</h2><p class="request">${esc(t.text)}</p>${t.files?.length ? `<p class="small"><span class="muted">Your files:</span> ${t.files.map(fileChip).join(" ")}</p>` : ""}
      ${cost}${ran.length ? `<details class="tp-detail"><summary class="small">Details</summary><p class="small muted">${esc(ran.join(" · "))}</p></details>` : ""}`;
  }

  /** The box under where it stands: steer it while it runs, start it again once it has ended. @param {any} t */
  function composerMode(t) { return ended(t) ? "again" : canResume(t) ? "resume" : t.waiting_item ? "waiting" : "steer"; }
  /** @param {any} t @param {string} mode */
  function composerHtml(t, mode) {
    if (mode === "again") {
      return `<label class="small muted" for="tp-text">Run it again with changes</label>
        <textarea id="tp-text" rows="3" maxlength="${MAX_TEXT_CHARS}">${esc(t.text)}</textarea>
        <div class="row"><button type="submit" class="primary">Start a new task</button></div>`;
    }
    const hint = { resume: "It is paused: your instruction goes with it when it continues.", waiting: "It goes on once you answer what it asks above.", steer: "Magnus reads this before its next step." }[mode];
    return `<label class="small muted" for="tp-text">Steer Magnus</label>
      <textarea id="tp-text" rows="2" maxlength="${MAX_TEXT_CHARS}" placeholder="Tell Magnus what to change or do next…"></textarea>
      <div class="row"><button type="submit" class="primary">${mode === "resume" ? "Steer and continue" : "Steer"}</button><span class="small muted">${esc(hint || "")}</span></div>`;
  }

  /** Draw one part of the page, only when what it shows changed (or `force`). @param {HTMLElement} main @param {string} key @param {string} html @param {boolean} [force] */
  function part(main, key, html, force = false) {
    const el = /** @type {any} */ (main.querySelector(`[data-tp="${key}"]`));
    if (!el) return false;
    if (force) el._html = null;
    el.hidden = !html;
    return paint(el, html);
  }

  /** @param {any} t */
  function follow(t) {
    if (t.status === "running" && !S.live) {
      S.liveText = "";
      S.live = Magnus.live(t.task_id, (/** @type {string} */ txt) => {
        S.liveText += txt;
        const el = document.querySelector("[data-tp-live]");
        if (el) { el.textContent = S.liveText; el.hidden = false; }
      });
    } else if (t.status !== "running" && S.live) { S.live(); S.live = null; }
  }

  /** Its steps, read again only when the task moved on. @param {any} t */
  async function timelineOf(t) {
    const seen = JSON.stringify([t.status, t.usage, t.plan_version, t.waiting_item, t.status_line]);
    if (S.timeline && seen === S.seen) return S.timeline;
    // Not read this time: the page keeps what it showed and tries again on the next draw.
    const tl = await Server.tasks.timeline(t.task_id).catch(() => null);
    if (tl) S.seen = seen;
    return tl || S.timeline;
  }

  /** @param {HTMLElement} main @param {string} id */
  async function show(main, id) {
    const seq = App.seq;
    Object.assign(S, { id, task: null, timeline: null, seen: "", editing: null, liveText: "", mode: "" });
    if (S.live) { S.live(); S.live = null; }
    paint(main, `<article class="task-page" data-task-page="${esc(id)}">
      <header data-tp="head"></header>
      <section data-tp="waiting" hidden></section>
      <pre class="tp-live" data-tp-live hidden></pre>
      <div class="tp-grid">
        <div class="tp-main">
          <section data-tp="steps"></section>
          <section data-tp="plan"></section>
          <form class="tp-composer" data-tp-composer></form>
        </div>
        <div class="tp-aside">
          <section data-tp="result" hidden></section>
          <section data-tp="request"></section>
        </div>
      </div>
    </article>`);
    const draw = async () => {
      const t = await Server.tasks.get(id);
      if (seq !== App.seq) return;
      S.task = t;
      follow(t);
      // Once it has ended its result leads, and starting it again is at the foot.
      main.querySelector(".task-page")?.toggleAttribute("data-ended", ended(t));
      part(main, "head", headHtml(t));
      part(main, "waiting", waitingHtml(t));
      if (part(main, "result", resultHtml(t))) {
        const frame = main.querySelector("[data-tp-result]");
        if (frame) fill(frame, deliverable(t), id, t);
      }
      if (!S.editing) part(main, "plan", planHtml(t));
      part(main, "request", requestHtml(t));
      const mode = composerMode(t);
      if (mode !== S.mode) { S.mode = mode; paint(/** @type {HTMLElement} */ (main.querySelector("[data-tp-composer]")), composerHtml(t, mode)); }
      part(main, "steps", stepsHtml(t, S.timeline));
      const tl = await timelineOf(t);
      if (seq !== App.seq) return;
      S.timeline = tl;
      part(main, "steps", stepsHtml(t, tl));
    };
    await draw();
    App.redraw = draw;
    onLeave(() => {
      if (App.redraw === draw) App.redraw = null;
      if (S.live) { S.live(); S.live = null; }
      if (typeof voice !== "undefined" && voice.entry === `task:${id}`) hush();
    });
    main.addEventListener("click", e => act(e, main, draw));
    main.addEventListener("input", e => edit(e));
    main.addEventListener("change", e => edit(e));
    main.addEventListener("submit", e => submit(e, main, draw));
  }

  /** A field of the plan being edited. @param {Event} e */
  function edit(e) {
    const f = /** @type {HTMLInputElement} */ (e.target);
    const row = f.closest?.("[data-i]"), key = f.dataset?.unit;
    if (!S.editing || !row || !key) return;
    S.editing.units[Number(/** @type {HTMLElement} */ (row).dataset.i)][key] = f.value;
  }

  /** A fresh id for a step the person adds. */
  function newId() {
    const used = new Set(S.editing.units.map((/** @type {any} */ u) => u.id));
    let n = S.editing.units.length + 1;
    while (used.has(`u${n}`)) n++;
    return `u${n}`;
  }

  /** The result as text, to copy or download. @param {HTMLElement} main */
  function resultText(main) {
    const frame = /** @type {HTMLIFrameElement | null} */ (main.querySelector("[data-tp-result]"));
    return S.task?.summary || frame?.contentDocument?.body?.innerText || "";
  }

  /** Copy, download, show full screen or read aloud the result. @param {string} what @param {HTMLElement} main */
  async function onResult(what, main) {
    const t = S.task, text = resultText(main);
    if (what === "copy") {
      if (!text || !navigator.clipboard?.writeText) { toast("Nothing to copy yet."); return; }
      await navigator.clipboard.writeText(text); toast("Copied.");
    } else if (what === "download") {
      if (!text) { toast("Nothing to download yet."); return; }
      const name = `${String(t.title || "result").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "result"}.md`;
      const url = URL.createObjectURL(new Blob([text], { type: "text/markdown;charset=utf-8" }));
      const link = Object.assign(document.createElement("a"), { href: url, download: name });
      document.body.append(link); link.click(); link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } else if (what === "full-screen") {
      /** @type {HTMLElement | null} */ (main.querySelector("[data-tp-result]"))?.requestFullscreen?.().catch(() => {});
    }
  }

  /** @param {Event} e @param {HTMLElement} main @param {() => Promise<void>} draw */
  async function act(e, main, draw) {
    const t = S.task;
    const u = /** @type {HTMLElement} */ (e.target).closest?.("[data-tp-unit]");
    if (u && S.editing) {
      const units = S.editing.units, row = u.closest("[data-i]"), i = row ? Number(/** @type {HTMLElement} */ (row).dataset.i) : -1;
      const how = /** @type {HTMLElement} */ (u).dataset.tpUnit;
      if (how === "add") units.push({ id: newId(), goal: "", status: "pending" });
      else if (how === "remove") units.splice(i, 1);
      else if (how === "up" && i > 0) [units[i - 1], units[i]] = [units[i], units[i - 1]];
      else if (how === "down" && i < units.length - 1) [units[i + 1], units[i]] = [units[i], units[i + 1]];
      part(main, "plan", planHtml(t), true);
      return;
    }
    const listen = /** @type {HTMLElement} */ (e.target).closest?.("[data-voice-entry]");
    if (listen && t) { if (/** @type {HTMLElement} */ (listen).dataset.act === "hush") await hush(); else await readAloud(t.spoken, `task:${t.task_id}`); return; }
    const b = /** @type {HTMLElement} */ (e.target).closest?.("[data-tp-act]");
    if (!b || !t) return;
    const what = /** @type {HTMLElement} */ (b).dataset.tpAct || "";
    try {
      if (["copy", "download", "full-screen"].includes(what)) { await onResult(what, main); return; }
      if (what === "pause") { await Server.tasks.pause(t.task_id); toast("Paused. Steer it, or resume it when you are ready."); }
      else if (what === "resume") await Server.tasks.resume(t.task_id);
      else if (what === "stop") { if (!await ask("Stop this task? What it already did stays done.", "Stop")) return; await Server.tasks.cancel(t.task_id); }
      else if (what === "edit-plan") {
        S.editing = { version: t.plan_version || 0, units: (t.plan?.units || []).map((/** @type {any} */ x) => ({ id: x.id, goal: x.goal, done_when: x.done_when || "", status: x.status || "pending" })) };
        if (!S.editing.units.length) S.editing.units.push({ id: "u1", goal: "", status: "pending" });
        part(main, "plan", planHtml(t), true);
        /** @type {HTMLElement | null} */ (main.querySelector("[data-unit=goal]"))?.focus();
        return;
      } else if (what === "cancel-plan") S.editing = null;
      else if (what === "save-plan") {
        const units = S.editing.units.filter((/** @type {any} */ x) => String(x.goal || "").trim());
        if (!units.length) { toast("A plan needs at least one step."); return; }
        await Server.tasks.plan(t.task_id, { version: S.editing.version, units });
        S.editing = null;
        toast("Plan saved. Magnus follows it from its next step.");
      } else return;
    } catch (err) { toast(/** @type {Error} */ (err).message); return; }
    /** @type {any} */ (main.querySelector('[data-tp="plan"]'))._html = null;
    await draw();
  }

  /** @param {Event} e @param {HTMLElement} main @param {() => Promise<void>} draw */
  async function submit(e, main, draw) {
    if (!(/** @type {HTMLElement} */ (e.target)).matches?.("[data-tp-composer]")) return;
    e.preventDefault();
    const box = /** @type {HTMLTextAreaElement | null} */ (main.querySelector("#tp-text"));
    const text = box?.value.trim() || "";
    const t = S.task;
    if (!text || !t) { toast("Write something first."); return; }
    const btn = /** @type {HTMLButtonElement | null} */ (main.querySelector("[data-tp-composer] button[type=submit]"));
    if (btn) btn.disabled = true;
    try {
      if (S.mode === "again") {
        const r = await Server.tasks.start(text, t.project || undefined);
        toast("Started.");
        location.hash = `#/task/${enc(r.task_id)}`;
        return;
      }
      await Server.tasks.steer(t.task_id, text);
      if (S.mode === "resume") await Server.tasks.resume(t.task_id);
      toast(S.mode === "resume" ? "Sent. It continues with your instruction." : "Sent. Magnus reads it before its next step.");
      if (box) box.value = "";
      await draw();
    } catch (err) { toast(/** @type {Error} */ (err).message); }
    finally { if (btn) btn.disabled = false; }
  }

  return { show };
})();
