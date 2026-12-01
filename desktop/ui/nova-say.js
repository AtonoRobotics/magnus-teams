// Nova says the state of the conversation where the person is typing
// (decisions/2026-11-21-aurora-reasoning.md, 2026-11-21-aurora-alerts.md):
// - above the composer, a line says the state its conversation is in
//   ("Ready · standing by", "Working…"), in that state's colour;
// - the composer grows and shrinks smoothly as the person types;
// - what the app would say in a toast ("Allowed.", "Saved.") is said in that
//   line for as long as the toast would show (`tell`), so nothing floats
//   over the stage.
// An answer's steps are the chat's own, drawn inline in every style
// (decisions/2026-12-01-answers-keep-their-steps.md).
"use strict";

/** How long the composer takes to grow or shrink by a line. */
const SAY_GROW_MS = 180;

const NovaSay = (() => {
  const SAY_WORDS = {
    ready: "Ready · standing by",
    idle: "Ready · standing by",
    listening: "Listening · speak naturally…",
    thinking: "Thinking & planning…",
    planning: "Planning next steps…",
    working: "Working…",
    executing: "Working…",
    control: "You're in control",
    takeover: "You're in control",
    waiting: "Needs you · a decision is waiting",
    needs: "Needs you · a decision is waiting",
    done: "Done · ready for your review",
    failed: "Stopped with a problem",
  };

  const on = () => typeof Theme !== "undefined" && typeof Theme.stage === "function" && Theme.stage(document.documentElement.dataset.style);
  const moving = () => document.documentElement.dataset.motion === "full";

  /**
   * Whether a running answer's task has laid out a plan and started none of
   * it yet.
   * @param {string} task
   */
  function planned(task) {
    const t = typeof UIStore !== "undefined" ? UIStore.getTask(task) : null;
    const units = (t?.plan && Array.isArray(t.plan.units) ? t.plan.units : []).filter((/** @type {any} */ u) => u.status !== "dropped");
    return units.length > 0 && units.every((/** @type {any} */ u) => u.status !== "done" && u.status !== "active");
  }

  /**
   * The state the line above a composer speaks of: the person's own
   * (listening, in control of the computer), or else this conversation's
   * work only. Work running elsewhere has its own card and tile; under an
   * answered conversation the line said "Working…" for it (2026-11-28, the
   * installed app on test.427: "pong", answered in 3s, still "working").
   * Its last open turn is the answer at work: running while it has a slot
   * for the words coming, else waiting on the person; one that failed or
   * was stopped is not open.
   */
  function threadState() {
    const own = document.documentElement.dataset.novaAvatarState || "";
    if (own === "listening" || own === "control") return own;
    const thread = document.getElementById("thread");
    if (!thread) return "ready";
    if (thread.querySelector(".st.need")) return "waiting";
    const turns = [...thread.querySelectorAll('.entry[data-kind="turn"]')].filter(t => !t.querySelector(".bad"));
    const turn = turns[turns.length - 1];
    const live = /** @type {HTMLElement|null} */ (turn?.querySelector("[data-live]") || null);
    if (turn && !live) return "waiting";
    const stepping = !!turn?.querySelector('[data-step-state="running"]');
    if (stepping || thread.querySelector('.st.working, .tcard:is([data-status="running"], [data-status="working"])')) return "working";
    if (!live) return "ready";
    if (planned(live.dataset.live || "")) return "planning";
    if (!live.textContent?.trim() && turn?.querySelector("[data-step-state]")) return "working";
    return "thinking";
  }

  /** The line above each composer saying the state this conversation is in. */
  function say() {
    const key = threadState();
    const words = SAY_WORDS[/** @type {keyof typeof SAY_WORDS} */ (key)] || SAY_WORDS.ready;
    document.querySelectorAll(".composer-slot > .say, .composer-slot > form.say").forEach(form => {
      const slot = form.parentElement;
      if (!slot) return;
      let line = slot.querySelector(":scope > .nova-say-state");
      if (!line) {
        line = document.createElement("div");
        line.className = "nova-say-state";
        line.innerHTML = '<span class="nova-state-dot" aria-hidden="true"></span><span class="nova-say-text" aria-hidden="true"></span><span class="nova-say-told" role="status"></span>';
        slot.insertBefore(line, form);
      }
      const text = line.querySelector(".nova-say-text");
      if (text && text.textContent !== words) text.textContent = words;
      const state = SAY_WORDS[/** @type {keyof typeof SAY_WORDS} */ (key)] ? key : "ready";
      if (/** @type {HTMLElement} */ (line).dataset.state !== state) /** @type {HTMLElement} */ (line).dataset.state = state;
    });
  }

  /**
   * Says what a toast would, in the composer's line, for `ms`.
   * @param {string} msg @param {number} ms
   * @returns {boolean} whether it was said here (no line shown: no)
   */
  function tell(msg, ms) {
    if (!on()) return false;
    // At rest the line is hidden until it has something to say (nova.css), so
    // a line counts as shown if it shows once it is saying this.
    const line = /** @type {HTMLElement|undefined} */ ([...document.querySelectorAll(".nova-say-state")].find(l => {
      const had = l.hasAttribute("data-told");
      l.setAttribute("data-told", "");
      const shown = /** @type {HTMLElement} */ (l).offsetParent !== null;
      if (!had) l.removeAttribute("data-told");
      return shown;
    }));
    const told = line?.querySelector(".nova-say-told");
    if (!line || !told) return false;
    told.textContent = msg;
    line.setAttribute("data-told", "");
    clearTimeout(Number(line.dataset.toldTimer));
    line.dataset.toldTimer = String(setTimeout(() => { line.removeAttribute("data-told"); told.textContent = ""; }, ms));
    return true;
  }

  /** Leaves the page as the other styles have it. */
  function off() {
    document.querySelectorAll(".nova-say-state").forEach(el => el.remove());
  }

  // The composer's own listener sets its new height; the height it is drawn
  // at is taken first (capture), and one change per frame plays before the
  // frame shows, from the height drawn to the height the composer set.
  /** @type {WeakSet<HTMLElement>} */
  const growing = new WeakSet();
  document.addEventListener("input", e => {
    const box = /** @type {HTMLElement} */ (e.target);
    if (!on() || !moving() || !(box instanceof HTMLTextAreaElement) || !box.closest(".say") || growing.has(box)) return;
    growing.add(box);
    // A grow still playing is stopped first: the composer measures its text
    // at the height it is drawn at, and would take the animated one.
    const from = box.offsetHeight;
    box.getAnimations().forEach(a => a.cancel());
    requestAnimationFrame(() => {
      growing.delete(box);
      const to = parseFloat(box.style.height) || box.offsetHeight;
      if (Math.abs(to - from) >= 1) box.animate([{ height: `${from}px` }, { height: `${to}px` }], { duration: SAY_GROW_MS, easing: "cubic-bezier(.22,1,.36,1)" });
    });
  }, true);

  let queued = 0;
  const soon = () => { if (!queued) queued = requestAnimationFrame(() => { queued = 0; if (on()) say(); else off(); }); };
  function init() {
    if (typeof UIStore !== "undefined") UIStore.subscribe("tasksById", () => { if (on()) say(); });
    NovaCore.onDom(soon);
    NovaCore.onState(() => { if (on()) say(); });
    window.addEventListener("magnus-theme", soon);
    window.addEventListener("magnus-render", soon);
    soon();
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();

  return { on, tell, threadState };
})();
