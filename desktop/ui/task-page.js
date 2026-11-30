// The page of a task started with no conversation (#/task/{id};
// decisions/2026-11-30-a-task-page-to-steer-from.md). Work makes no thread,
// so its task is its own place: where it stands, what it waits on, a box to
// steer it, its plan (which the person may edit while it runs), its result
// and every step it took. Once it has ended, the box starts it again
// with the request as the person changes it. A task with a conversation
// still opens beside that conversation.
"use strict";

const TaskPage = (() => {
  /** The longest steer or request the server takes (compose::MAX_TEXT). */
  const MAX_TEXT_CHARS = 4000;
  const STATUSES = ["pending", "active", "done", "dropped"];

  /** What the open page holds: its task, the plan being edited, the live text. */
  const S = { id: "", task: /** @type {any} */ (null), editing: /** @type {any} */ (null), steps: false, live: /** @type {any} */ (null), liveText: "", mode: "" };

  const ended = (/** @type {any} */ t) => ENDED.includes(t.status);
  const canResume = (/** @type {any} */ t) => t.status === "suspended" && !t.waiting_item;

  /** @param {any} t */
  function headHtml(t) {
    // A finished task says so here: in a conversation its result says it.
    const pill = standing(t)[1] || chip(t.status);
    const why = t.waiting_on ? `<span class="muted">${esc(WAITING[t.waiting_on] || "")}</span>` : t.status === "running" && t.status_line ? statusLineSlot(t, "muted") : "";
    const acts = [
      t.status === "running" ? `<button type="button" data-tp-act="pause">Pause</button>` : "",
      canResume(t) ? `<button type="button" class="primary" data-tp-act="resume">Resume</button>` : "",
      !ended(t) ? `<button type="button" data-tp-act="stop">Stop</button>` : trashButton(t.task_id, "Delete task", "#/tasks"),
    ].join("");
    return `<a class="small tp-back" href="#/tasks">← Tasks</a>
      <h1 class="tp-title">${esc(t.title || t.text)}</h1>
      <div class="row small tp-state">${pill}${why}</div>
      <div class="row tp-acts">${acts}${moveControl(t.task_id, t.project, App.projects)}</div>`;
  }

  /** The decisions it waits on, as the same cards as everywhere. @param {any} t */
  function waitingHtml(t) {
    const items = (App.inbox || []).filter((/** @type {any} */ i) => i.task_id === t.task_id && i.status === "open");
    return items.map((/** @type {any} */ i) => card(i, [])).join("");
  }

  /** @param {any} u @param {number} i @param {number} n */
  function unitEditor(u, i, n) {
    return `<li class="tp-unit" data-i="${i}">
      <span class="mono small faint">${esc(u.id)}</span>
      <textarea rows="2" data-unit="goal" aria-label="Step ${i + 1}">${esc(u.goal || "")}</textarea>
      <input data-unit="done_when" value="${esc(u.done_when || "")}" placeholder="Done when… (optional)" aria-label="Step ${i + 1} is done when">
      <div class="row small">
        <select data-unit="status" aria-label="Step ${i + 1} status">${STATUSES.map(s => `<option${(u.status || "pending") === s ? " selected" : ""}>${s}</option>`).join("")}</select>
        <button type="button" class="link small" data-tp-unit="up"${i ? "" : " disabled"}>Move up</button>
        <button type="button" class="link small" data-tp-unit="down"${i < n - 1 ? "" : " disabled"}>Move down</button>
        <button type="button" class="link small" data-tp-unit="remove">Remove</button>
      </div></li>`;
  }

  /** The plan, read or, while the person edits it, as a form. @param {any} t */
  function planHtml(t) {
    if (S.editing) {
      const units = S.editing.units;
      return `<h2>Plan <span class="small muted">editing version ${esc(S.editing.version)}</span></h2>
        <ol class="tp-units">${units.map((u, i) => unitEditor(u, i, units.length)).join("")}</ol>
        <div class="row"><button type="button" data-tp-unit="add">Add a step</button></div>
        <p class="small muted">Magnus follows your plan from its next step and keeps it up to date as it works.</p>
        <div class="row"><button type="button" class="primary" data-tp-act="save-plan">Save plan</button><button type="button" data-tp-act="cancel-plan">Cancel</button></div>`;
    }
    const edit = ended(t) ? "" : `<button type="button" class="link small" data-tp-act="edit-plan">${t.plan?.units?.length ? "Edit plan" : "Add a plan"}</button>`;
    return `<div class="spread"><h2>Plan</h2>${edit}</div>${plan(t)}`;
  }

  /** What it delivered, its files, how it was checked and the person's verdict. @param {any} t */
  function resultHtml(t) {
    const view = deliverable(t), files = latestOutputs(t);
    if (!view.length && !files.length && !ended(t)) return "";
    return `<h2>Result</h2>
      ${view.length ? `<iframe class="composed" sandbox="allow-same-origin" title="The result" data-tp-result></iframe>` : `<p class="empty">No result.</p>`}
      ${files.length ? `<div class="frows">${files.map((/** @type {any} */ f) => fileRow(f, t.project)).join("")}</div>` : ""}
      ${evidenceSection(t)}
      ${ended(t) ? verdictBar(t.task_id, t.verdict) : ""}`;
  }

  /** Every step it took, read when the person opens them. @param {any} tl */
  function stepsHtml(tl) {
    return `<div class="spread"><h2>Steps</h2><button type="button" class="link small" data-tp-act="steps">${S.steps ? "Hide steps" : "Show every step"}</button></div>${S.steps && tl ? trace(tl) : ""}`;
  }

  /** @param {any} t */
  function requestHtml(t) {
    return `<h2>Request</h2><p class="request">${esc(t.text)}</p>${t.files?.length ? `<p class="small"><span class="muted">Your files:</span> ${t.files.map(fileChip).join(" ")}</p>` : ""}`;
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

  /** @param {HTMLElement} main @param {string} id */
  async function show(main, id) {
    const seq = App.seq;
    Object.assign(S, { id, task: null, editing: null, steps: false, liveText: "", mode: "" });
    if (S.live) { S.live(); S.live = null; }
    paint(main, `<article class="task-page" data-task-page="${esc(id)}">
      <header data-tp="head"></header>
      <section data-tp="waiting" hidden></section>
      <pre class="tp-live" data-tp-live hidden></pre>
      <form class="tp-composer" data-tp-composer></form>
      <section data-tp="result" hidden></section>
      <section data-tp="plan"></section>
      <section data-tp="steps"></section>
      <section data-tp="request"></section>
    </article>`);
    const draw = async () => {
      const [t, tl] = await Promise.all([Server.tasks.get(id), S.steps ? Server.tasks.timeline(id) : null]);
      if (seq !== App.seq) return;
      S.task = t;
      follow(t);
      // Once it has ended its result leads, and starting it again is at the foot.
      main.querySelector(".task-page")?.toggleAttribute("data-ended", ended(t));
      part(main, "head", headHtml(t));
      part(main, "waiting", waitingHtml(t));
      if (!S.editing) part(main, "plan", planHtml(t));
      if (part(main, "result", resultHtml(t))) {
        const frame = main.querySelector("[data-tp-result]");
        if (frame) fill(frame, deliverable(t), id, t);
      }
      part(main, "steps", stepsHtml(tl));
      part(main, "request", requestHtml(t));
      const mode = composerMode(t);
      if (mode !== S.mode) { S.mode = mode; paint(/** @type {HTMLElement} */ (main.querySelector("[data-tp-composer]")), composerHtml(t, mode)); }
    };
    await draw();
    App.redraw = draw;
    onLeave(() => { if (App.redraw === draw) App.redraw = null; if (S.live) { S.live(); S.live = null; } });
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
    const b = /** @type {HTMLElement} */ (e.target).closest?.("[data-tp-act]");
    if (!b || !t) return;
    const what = /** @type {HTMLElement} */ (b).dataset.tpAct;
    try {
      if (what === "pause") { await Server.tasks.pause(t.task_id); toast("Paused. Steer it, or resume it when you are ready."); }
      else if (what === "resume") await Server.tasks.resume(t.task_id);
      else if (what === "stop") { if (!await ask("Stop this task? What it already did stays done.", "Stop")) return; await Server.tasks.cancel(t.task_id); }
      else if (what === "steps") S.steps = !S.steps;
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
      await steer(t.task_id, text, S.mode === "resume");
      if (box) box.value = "";
      await draw();
    } catch (err) { toast(/** @type {Error} */ (err).message); }
    finally { if (btn) btn.disabled = false; }
  }

  /**
   * Steer a task, here or in the panel beside a conversation; a paused one
   * continues with it when `andResume`.
   * @param {string} id @param {string} text @param {boolean} [andResume]
   */
  async function steer(id, text, andResume = false) {
    await Server.tasks.steer(id, text);
    if (andResume) await Server.tasks.resume(id);
    toast(andResume ? "Sent. It continues with your instruction." : "Sent. Magnus reads it before its next step.");
  }

  return { show, steer };
})();
