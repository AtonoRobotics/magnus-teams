// Nova says the state of the conversation where the person is typing
// (decisions/2026-11-21-aurora-reasoning.md). In a real browser, with the
// app's sheets, nova.js and nova-say.js on a page shaped like a
// conversation:
// - above the composer a line says the state: Thinking while an answer is
//   at work with nothing done yet, Working once it has a step running, Ready
//   with the answer in; in its colour (working in the accent's text colour);
// - work running elsewhere does not make this conversation's line say it;
// - the composer's rim brightens on focus, and it grows over time as the
//   person types;
// - other styles have none of it.
// An answer's steps are the chat's own (decisions/2026-12-01-answers-keep-their-steps.md).
//
// MAGNUS_CHROMIUM  Chrome to drive
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { sheets, scripts, nova } from "./nova-kit.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, "../..");
const { chromium } = createRequire(import.meta.url)(join(root, "browser/node_modules/playwright-core"));
const exe = process.env.MAGNUS_CHROMIUM;
if (!exe) { console.error("MAGNUS_CHROMIUM is not set"); process.exit(2); }

// A turn at work as the chat draws it: its steps' list, filled in place, and
// the slot its words come into.
const running = `<div class="entry agent" data-entry="a:t4" data-kind="turn"><div class="msg magnus"><div class="small faint">Working on it…</div><ol class="step-list" data-steps-live="t4"></ol><div class="pre" data-live="t4"></div></div></div>`;
const answered = `<div class="entry agent" data-entry="a:t4" data-kind="answer"><div class="msg magnus" data-answer data-task="t4"><div class="byline small faint">Magnus</div><div class="answer-body"><p>The flights are compared.</p></div></div></div>`;

const page = `<!doctype html><html>
<head><style>${sheets()}</style></head>
<body>${nova()}<div class="shell"><main id="main"><section class="conv"><header class="conv-head"><div class="row"></div></header>
  <div class="thread" id="thread">${running}</div>
  <div class="composer-slot" id="slot"><form class="say"><textarea id="msg" rows="1"></textarea><div class="say-bar"></div></form></div>
</section></main></div>
${scripts(["nova.js", "nova-say.js"])}
<script>const box = document.getElementById("msg"); box.addEventListener("input", () => { box.style.height = "auto"; box.style.height = box.scrollHeight + "px"; });</script></body></html>`;

const browser = await chromium.launch({ executablePath: exe, args: ["--no-sandbox", "--disable-dev-shm-usage"] });
const failures = [];
const check = (what, fn) => { try { fn(); console.log(`ok - ${what}`); } catch (e) { failures.push(`${what}: ${e.message}`); console.log(`not ok - ${what}`); } };
try {
  const p = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  p.on("pageerror", e => failures.push(`page error: ${e.message}`));
  await p.setContent(page);
  await p.waitForTimeout(300);
  const said = () => p.evaluate(() => ({ line: document.querySelector("#slot > .nova-say-state .nova-say-text")?.textContent, state: document.documentElement.dataset.novaState }));

  const thinking = await said();
  check("while an answer has done nothing yet, the line and Nova say Thinking", () => assert.deepEqual(thinking, { line: "Thinking & planning…", state: "thinking" }));
  await p.evaluate(() => { const l = document.querySelector('[data-steps-live="t4"]'); if (l) l.innerHTML = '<li data-step-state="running"><span class="step-mark">…</span><span>Searching the web</span></li>'; });
  await p.waitForTimeout(300);
  const working = await said();
  check("once it has a step running, they say Working", () => assert.deepEqual(working, { line: "Working…", state: "executing" }));
  await p.evaluate(a => { document.getElementById("thread").innerHTML = a; }, answered);
  await p.waitForTimeout(300);
  const after = await said();
  check("with the answer in, the line is Ready again", () => assert.deepEqual(after, { line: "Ready · standing by", state: "idle" }));

  // The composer: the state above it, its rim on focus, growth over time.
  const line = await p.evaluate(() => { const l = document.querySelector("#slot > .nova-say-state"); return { text: l?.textContent, next: l?.nextElementSibling?.matches(".say"), color: l && getComputedStyle(l).color }; });
  // Work running elsewhere has its own card: under this conversation, whose
  // answer is in, the line stays at rest (installed app, test.427: "pong",
  // answered in 3s, and the line still said "Working across your apps…").
  await p.evaluate(() => { document.body.insertAdjacentHTML("beforeend", '<div id="elsewhere"><div class="tcard" data-status="running"></div></div>'); });
  await p.waitForTimeout(450);
  const elsewhere = await p.evaluate(() => ({ app: document.documentElement.dataset.novaAvatarState, line: document.querySelector(".nova-say-state")?.textContent }));
  await p.evaluate(() => { document.getElementById("elsewhere")?.remove(); });
  await p.waitForTimeout(300);
  check("work elsewhere does not say this answered conversation is working", () => assert.deepEqual([elsewhere.app, elsewhere.line], ["working", "Ready · standing by"], JSON.stringify(elsewhere)));
  await p.evaluate(() => { document.getElementById("thread").insertAdjacentHTML("beforeend", '<span class="st working"></span>'); });
  await p.waitForTimeout(450);
  const busy = await p.evaluate(() => { const l = document.querySelector(".nova-say-state"), probe = document.createElement("i"); probe.style.color = "var(--accent-text)"; document.body.append(probe); const accent = getComputedStyle(probe).color; probe.remove(); return { text: l.textContent, color: getComputedStyle(l).color, accent }; });
  check("above the composer a line says the state Magnus is in", () => assert.deepEqual([line.text, line.next, busy.text], ["Ready · standing by", true, "Working…"]));
  check("the line takes the state's colour", () => assert.deepEqual([line.color !== busy.color, busy.color], [true, busy.accent]));
  const rim = () => p.evaluate(() => getComputedStyle(document.querySelector("#slot .say")).borderTopColor);
  const rimBefore = await rim();
  await p.focus("#msg");
  await p.waitForTimeout(150);
  const rimFocused = await rim();
  const strong = await p.evaluate(() => { const probe = document.createElement("i"); probe.style.color = "var(--line-strong)"; document.body.append(probe); const c = getComputedStyle(probe).color; probe.remove(); return c; });
  check("the composer's rim brightens on focus", () => assert.deepEqual([rimBefore !== rimFocused, rimFocused], [true, strong]));
  // Each height change the composer is given, as it is asked for.
  await p.evaluate(() => { window.GREW = []; const animate = Element.prototype.animate; Element.prototype.animate = function (k, o) { if (this.id === "msg") window.GREW.push(k.map(x => x.height)); return animate.call(this, k, o); }; });
  await p.keyboard.type("Line one");
  await p.keyboard.press("Shift+Enter");
  await p.keyboard.type("Line two");
  await p.keyboard.press("Shift+Enter");
  await p.waitForTimeout(100);
  const grew = await p.evaluate(() => window.GREW);
  check("the composer grows over time as the person types", () => assert.ok(grew.length > 0 && grew.every(([a, b]) => parseFloat(b) > parseFloat(a)), JSON.stringify(grew)));

  // Other styles have none of it.
  await p.evaluate(() => Theme.set({ style: "classic" }));
  await p.waitForTimeout(150);
  const plain = await p.evaluate(() => !!document.querySelector(".nova-say-state"));
  check("another style has no state line", () => assert.equal(plain, false));
} finally {
  await browser.close();
}
if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
