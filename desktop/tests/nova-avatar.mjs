// Magnus as an avatar (decisions/2026-11-21-aurora-avatar.md), in a real
// browser, on a page with the navigation's mark and a new conversation's
// heading, as the app draws them:
// - the chosen avatar (here the orb; Nova starts with Pip) is mounted in both, as a button named with
//   the state in words; the mark's slot is no longer hidden;
// - the avatar is replaceable: another one named for the style is mounted
//   in its place, the orb taken down, and it is told the state;
// - it follows the state: ready, listening, thinking, planning, working,
//   waiting on you, the person in control; done shows when a run is seen
//   ending well and then ready again; failed when one ends badly; a run
//   stopped by the person, or one already ended when first seen, is ready;
// - the orb's colour follows the state;
// - clicking it opens the decision waiting on the person, else Activity;
// - it leans toward the pointer;
// - it moves in full motion, is still with reduced motion, and stops
//   drawing while the window is hidden;
// - another style has no avatar.
//
// MAGNUS_CHROMIUM  Chrome to drive
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { sheets, scripts } from "./nova-kit.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const read = (/** @type {string} */ n) => readFileSync(join(here, "../ui", n), "utf8");
const { chromium } = createRequire(import.meta.url)(join(root, "browser/node_modules/playwright-core"));
const exe = process.env.MAGNUS_CHROMIUM;
if (!exe) { console.error("MAGNUS_CHROMIUM is not set"); process.exit(2); }

const html = `<!doctype html><html><head><style>${sheets()}</style></head>
<body data-navigation="expanded"><script>${read("theme.js")}</script><script>Theme.set({ style: "nova", mode: "dark", motion: "full", avatar: "orb" });</script>
<script>var FX = { opened: [], needs: [] }; function openPanel(what, o) { FX.opened.push(what); } function needsMe() { return FX.needs; }</script>
<div class="shell"><nav class="side"><div class="brand"><span class="logo" aria-hidden="true"><svg width="20" height="20"></svg></span><span class="brand-name">Magnus</span></div></nav>
<main id="main"><div class="hello-head"><h1 class="hello-title">What should Magnus do?</h1></div><div id="thread"></div></main></div>
${scripts(["ui-store.js", "nova-avatar.js", "nova-orb.js"])}</body></html>`;

const browser = await chromium.launch({ executablePath: exe, args: ["--no-sandbox", "--disable-dev-shm-usage"] });
/** @type {string[]} */
const failures = [];
const check = (/** @type {string} */ what, /** @type {() => void} */ fn) => { try { fn(); console.log(`ok - ${what}`); } catch (e) { failures.push(`${what}: ${/** @type {Error} */ (e).message}`); console.log(`not ok - ${what}`); } };
try {
  const p = await browser.newPage({ viewport: { width: 1000, height: 700 } });
  p.on("pageerror", e => failures.push(`page error: ${e.message}`));
  await p.setContent(html);
  await p.waitForTimeout(600);
  const tick = () => p.waitForTimeout(500);
  /** The avatars' state and names. */
  const seen = () => p.evaluate(() => [...document.querySelectorAll(".nova-avatar")].map(b => ({ state: /** @type {HTMLElement} */ (b).dataset.state, name: b.getAttribute("aria-label"), canvas: !!b.querySelector("canvas") })));
  /** Puts the page's state and the conversation's last turn as given. */
  // NovaCore reads the state from the page (nova-core.js):
  // the voice button pressed is listening, the person's hold on the screen is control;
  // a turn at work has a slot for its words, and steps once it does something;
  // the turn becomes its answer, or shows a problem; a decision waiting is a need.
  const put = (/** @type {string} */ state, /** @type {null|"thinking"|"working"|"needs"|"answer"|"failed"} */ turn) => p.evaluate(([s, a]) => {
    document.getElementById("voice-on")?.remove();
    document.getElementById("held")?.remove();
    if (s === "listening") document.body.insertAdjacentHTML("beforeend", '<button id="voice-on" class="voice-in" aria-pressed="true"></button>');
    if (s === "takeover") document.body.insertAdjacentHTML("beforeend", '<span id="held" class="state-pill" data-pill="mine"></span>');
    const t = document.getElementById("thread");
    if (!t) return;
    const at = (/** @type {string} */ kind, /** @type {string} */ inner) => `<div class="entry agent" data-entry="a:t1" data-kind="${kind}"><div class="msg magnus">${inner}</div></div>`;
    t.innerHTML = {
      thinking: at("turn", '<div class="small faint">Working on it…</div><ol class="step-list" data-steps-live="t1"></ol><div class="pre" data-live="t1"></div>'),
      working: at("turn", '<div class="small faint">Working on it…</div><ol class="step-list" data-steps-live="t1"><li data-step-state="running">Searching the web</li></ol><div class="pre" data-live="t1"></div>'),
      needs: at("turn", '<div class="small faint">Waiting for you</div>') + '<span class="st need"></span>',
      answer: at("answer", '<div class="answer-body"><p>Done.</p></div>'),
      failed: at("turn", '<div class="small bad">Could not answer: failed</div>'),
    }[a || ""] || "";
  }, /** @type {const} */ ([state, turn]));
  /** Puts a running task with a plan laid out and nothing started, as the store has it, for `ms`; the page reads the store while it holds anything. */
  const plan = (/** @type {number} */ ms) => p.evaluate(async w => {
    UIStore.setTask({ task_id: "t9", status: "running", plan: { units: [{ goal: "Find flights", status: "pending" }] } });
    await new Promise(r => setTimeout(r, w));
    const b = /** @type {HTMLElement} */ (document.querySelectorAll(".nova-avatar")[1]);
    UIStore.reset();
    return { state: b.dataset.state, name: b.getAttribute("aria-label") };
  }, ms);
  /** The orb's colour in the hero, averaged over what it draws (its core is near white in every state). */
  const colour = () => p.evaluate(() => {
    const c = /** @type {HTMLCanvasElement} */ (document.querySelector(".nova-avatar-hero canvas")), x = c.getContext("2d");
    const d = x?.getImageData(0, 0, c.width, c.height).data;
    if (!d) return [];
    const sum = [0, 0, 0, 0];
    for (let i = 0; i < d.length; i += 4) { const w = d[i + 3]; sum[0] += d[i] * w; sum[1] += d[i + 1] * w; sum[2] += d[i + 2] * w; sum[3] += w; }
    return sum[3] ? sum.slice(0, 3).map(v => Math.round(v / sum[3])) : [];
  });
  const snapshot = () => p.evaluate(() => /** @type {HTMLCanvasElement} */ (document.querySelector(".nova-avatar-hero canvas")).toDataURL());

  let a = await seen();
  check("the orb is mounted in the navigation and in a new conversation", () => assert.deepEqual(a.map(x => [x.state, x.canvas]), [["ready", true], ["ready", true]]));
  check("the avatar is a button named with the state in words", () => assert.equal(a[0].name, "Magnus is ready. Show what Magnus is doing"));
  const hidden = await p.evaluate(() => document.querySelector("nav.side .brand .logo")?.getAttribute("aria-hidden"));
  check("the navigation's slot is no longer aria-hidden", () => assert.equal(hidden, null));
  const names = await p.evaluate(() => [Theme.avatar("nova", "orb"), Theme.avatar("classic", "orb")]);
  check("Nova shows the chosen companion; Classic none", () => assert.deepEqual(names, ["orb", null]));

  // States.
  const states = [];
  for (const [s, turn, want] of /** @type {Array<[string, any, string]>} */ ([
    ["listening", null, "listening"], ["idle", "thinking", "thinking"], ["executing", "working", "working"],
    ["needs", "needs", "waiting"], ["takeover", null, "control"], ["idle", null, "ready"],
  ])) {
    await put(s, turn);
    await tick();
    const got = (await seen())[1];
    states.push([want, got.state, got.name]);
  }
  await put("idle", null);
  const planned = await plan(600);
  states.push(["planning", planned.state, planned.name]);
  check("it follows each state", () => assert.deepEqual(states.map(x => x[1]), states.map(x => x[0])));
  check("its name says each state", () => assert.ok(states.every(x => x[2]?.startsWith("Magnus is ")) && states.find(x => x[0] === "waiting")?.[2] === "Magnus is waiting on you. Show what Magnus is doing", JSON.stringify(states)));

  // Colour follows the state.
  await put("idle", null); await p.waitForTimeout(1200);
  const ready = await colour();
  await put("needs", "needs"); await p.waitForTimeout(1200);
  const waiting = await colour();
  check("ready is blue and waiting is amber", () => assert.ok(ready[2] > ready[0] && waiting[0] > waiting[2], JSON.stringify({ ready, waiting })));

  // A run's end.
  await put("executing", "working"); await tick();
  await put("idle", "answer"); await tick();
  const done = (await seen())[1].state;
  await p.waitForTimeout(4200);
  const after = (await seen())[1].state;
  check("done shows when a run ends well, then ready", () => assert.deepEqual([done, after], ["done", "ready"]));
  await put("executing", "working"); await tick();
  await put("idle", "failed"); await tick();
  const failed = (await seen())[1].state;
  await put("executing", "working"); await tick();
  await put("idle", null); await tick();
  const cancelled = (await seen())[1].state;
  check("failed shows when a run ends badly; one the person stopped is ready", () => assert.deepEqual([failed, cancelled], ["failed", "ready"]));
  await put("idle", null); await tick();
  await put("idle", "answer"); await tick();
  const earlier = (await seen())[1].state;
  check("an answer ended before it was seen leaves the avatar ready", () => assert.equal(earlier, "ready"));
  await put("idle", null);

  // Click.
  await p.click(".nova-avatar-hero");
  await p.evaluate(() => { FX.needs = [{ id: "i1" }]; });
  await p.click(".nova-avatar-nav");
  const opened = await p.evaluate(() => ({ panels: FX.opened, hash: location.hash }));
  check("clicking it shows Activity, or the decision waiting on the person", () => assert.deepEqual(opened, { panels: ["item:i1"], hash: "#/activity" }));
  await p.evaluate(() => { FX.needs = []; });

  // Motion: moving in full, still when reduced, stopped while hidden.
  await tick();
  const m1 = await snapshot(); await p.waitForTimeout(300); const m2 = await snapshot();
  check("in full motion it moves", () => assert.notEqual(m1, m2));
  await p.evaluate(() => Theme.set({ motion: "reduced" })); await p.waitForTimeout(800);
  const r1 = await snapshot(); await p.waitForTimeout(400); const r2 = await snapshot();
  check("with reduced motion it is still", () => assert.equal(r1, r2));
  await put("executing", "working"); await tick();
  const r3 = await snapshot();
  check("with reduced motion it is drawn again for a new state", () => assert.notEqual(r2, r3));
  await p.evaluate(() => Theme.set({ motion: "full" })); await tick();
  await p.evaluate(() => { Object.defineProperty(document, "hidden", { value: true, configurable: true }); document.dispatchEvent(new Event("visibilitychange")); });
  await p.waitForTimeout(200);
  const h1 = await snapshot(); await p.waitForTimeout(400); const h2 = await snapshot();
  check("while the window is hidden it does not draw", () => assert.equal(h1, h2));
  await p.evaluate(() => { Object.defineProperty(document, "hidden", { value: false, configurable: true }); document.dispatchEvent(new Event("visibilitychange")); });
  await put("idle", null); await tick();

  // Replaceable, and it leans toward the pointer.
  await p.evaluate(() => {
    /** @type {any} */ (window).calls = [];
    const calls = /** @type {any} */ (window).calls;
    NovaAvatar.define("test", (host, o) => { calls.push(["mount", o.size]); const el = document.createElement("i"); el.className = "test-avatar"; host.append(el); return { set: s => calls.push(["set", s]), look: (x, y) => calls.push(["look", Math.sign(x), Math.sign(y)]), destroy: () => { calls.push(["destroy"]); el.remove(); } }; });
    Theme.avatar = () => "test";
    dispatchEvent(new CustomEvent("magnus-theme"));
  });
  await tick();
  const box = await p.locator(".nova-avatar-hero").boundingBox();
  if (box) await p.mouse.move(box.x - 60, box.y + box.height + 60);
  const swapped = await p.evaluate(() => ({ calls: /** @type {any} */ (window).calls, canvases: document.querySelectorAll(".nova-avatar canvas").length, tests: document.querySelectorAll(".nova-avatar .test-avatar").length }));
  check("another avatar named for the style takes the orb's place", () => assert.deepEqual([swapped.canvases, swapped.tests], [0, 2]));
  check("it is mounted at each place's size and told the state", () => assert.deepEqual(swapped.calls.filter((/** @type {any[]} */ c) => c[0] !== "look").slice(0, 4), [["mount", 28], ["set", "ready"], ["mount", 84], ["set", "ready"]]));
  check("it is told where the pointer is", () => assert.ok(swapped.calls.some((/** @type {any[]} */ c) => c[0] === "look" && c[1] === -1 && c[2] === 1), JSON.stringify(swapped.calls)));

  // Another style.
  await p.evaluate(() => { Theme.avatar = s => (s === "nova" ? "orb" : null); Theme.set({ style: "classic" }); });
  await tick();
  const gone = await p.evaluate(() => ({ avatars: document.querySelectorAll(".nova-avatar").length, mark: !!document.querySelector("nav.side .brand .logo > svg") }));
  check("another style has no avatar, and keeps its mark", () => assert.deepEqual(gone, { avatars: 0, mark: true }));
} finally {
  await browser.close();
}
if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
console.log("nova avatar: all checks passed");
