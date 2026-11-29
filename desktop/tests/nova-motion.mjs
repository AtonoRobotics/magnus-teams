// Nova's motion plays once for what arrives, never for a repaint
// (decisions/2026-11-20-aurora-entrances-keyed.md). The app redraws a region
// by replacing its markup, so each live update makes new nodes; Nova keyed
// its entrances on the node and replayed the conversation, the panel and
// every answer on each update, which the owner saw as the window flashing.
// In a real browser, with nova.css and nova.js on a page shaped like the
// app's:
// - repainting the same conversation and panel starts no Nova animation;
// - an answer's new block is marked to enter before the browser first draws it;
// - a panel showing something new enters;
// - the hero arriving does not move the conversation's scroll;
// - focusing the composer does not change Nova's state;
// - the stage slides like the mockup's: opening work grows the panel's column
//   over time (not in one jump) with the panel at its own width, so it slides
//   in; closing leaves the panel's last frame sliding out, then gone.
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

const answer = blocks => `<div class="entry agent" data-entry="a1" data-kind="answer"><div class="answer-body">${blocks.map(b => `<p>${b}</p>`).join("")}</div></div>`;
const message = `<div class="entry me" data-entry="m1" data-kind="message"><div class="msg me">Plan the trip</div></div>`;
const card = status => `<div class="tcard" data-status="${status}"><span class="st">${status}</span></div>`;
const panel = key => `<div class="detail-head"></div><div class="detail-body" data-panel="${key}"><div class="layer"><h3>${key}</h3></div></div>`;
const page = `<!doctype html><html>
<head><style>${sheets()}</style></head>
<body>${nova()}<div class="shell">
  <nav class="side"><div class="brand"><span class="logo"><svg></svg></span></div></nav>
  <main id="main"><section class="conv"><div class="conv-head"><div class="row"></div></div>
    <div class="thread" id="thread" style="height:300px;overflow:auto">${message}${answer(["One", "Two"])}${card("done")}</div>
    <div id="composer"><div class="say"><textarea id="msg"></textarea></div></div></section></main>
  <aside class="detail" id="detail">${panel("activity")}</aside>
</div>${scripts(["nova.js"])}</body></html>`;

const browser = await chromium.launch({ executablePath: exe, args: ["--no-sandbox", "--disable-dev-shm-usage"] });
const failures = [];
const check = (what, fn) => { try { fn(); console.log(`ok - ${what}`); } catch (e) { failures.push(`${what}: ${e.message}`); console.log(`not ok - ${what}`); } };
try {
  const p = await browser.newPage();
  p.on("pageerror", e => failures.push(`page error: ${e.message}`));
  await p.setContent(page);
  await p.evaluate(() => { window.__anims = []; document.addEventListener("animationstart", e => { if (e.animationName.startsWith("nova") && e.animationName !== "novaDotPulse" && e.animationName !== "novaBeamSpin" && e.animationName !== "novaSweep") window.__anims.push(`${e.animationName} on ${e.target.dataset.entry || e.target.className}`); }, true); });
  await p.waitForTimeout(400);
  const took = () => p.evaluate(() => { const a = window.__anims; window.__anims = []; return a; });
  await took();

  // The same conversation and panel, repainted as app.js paint does.
  await p.evaluate(({ thread, detail }) => {
    document.getElementById("thread").innerHTML = thread;
    document.getElementById("detail").innerHTML = detail;
  }, { thread: message + answer(["One", "Two"]) + card("done"), detail: panel("activity") });
  await p.waitForTimeout(600);
  const replayed = await took();
  check("a repaint of the same conversation and panel starts no entrance", () => assert.deepEqual(replayed, []));

  // An answer grows by a block: only that block enters, and it is marked in
  // the same task as the repaint, before the browser draws it.
  const marked = await p.evaluate(html => new Promise(done => {
    document.getElementById("thread").innerHTML = html;
    requestAnimationFrame(() => done([...document.querySelectorAll("[data-entry=a1] .answer-body > p")].map(n => n.classList.contains("nova-stream-in"))));
  }), message + answer(["One", "Two", "Three"]) + card("done"));
  check("an answer's new block, and only it, is marked to enter before it is drawn", () => assert.deepEqual(marked, [false, false, true]));
  await p.waitForTimeout(600);
  await took();

  // The panel shows something else: it enters.
  await p.evaluate(detail => { document.getElementById("detail").innerHTML = detail; }, panel("files"));
  await p.waitForTimeout(600);
  const entered = await took();
  check("a panel showing something new enters", () => assert.ok(entered.some(a => a.endsWith("nova-view-in")), JSON.stringify(entered)));

  // The hero arrives in a scrolled conversation.
  const scroll = await p.evaluate(async () => {
    const t = document.getElementById("thread");
    t.insertAdjacentHTML("afterbegin", `<div style="height:900px;flex:none"></div>`);
    t.scrollTop = 200;
    window.__probe = { sh: t.scrollHeight, ch: t.clientHeight, top: t.scrollTop, ov: getComputedStyle(t).overflowY, d: getComputedStyle(t).display, h: getComputedStyle(t).height };
    t.insertAdjacentHTML("beforeend", `<div class="hello-head"><h1 class="hello-title">Hello</h1></div>`);
    await new Promise(r => setTimeout(r, 300));
    return t.scrollTop;
  });
  const probe = await p.evaluate(() => JSON.stringify(window.__probe));
  check("the hero arriving keeps the conversation where it was scrolled", () => assert.equal(scroll, 200, probe));

  // Focusing the composer is not the agent thinking.
  const state = await p.evaluate(async () => { document.getElementById("msg").focus(); await new Promise(r => setTimeout(r, 300)); return document.documentElement.dataset.novaState; });
  check("focusing the composer leaves Nova's state idle", () => assert.equal(state, "idle"));

  // The stage, in the app's shell.
  const sp = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  sp.on("pageerror", e => failures.push(`page error: ${e.message}`));
  await sp.setContent(page
    .replace("<body>", '<body data-navigation="expanded" data-workspace="conversation">')
    .replace('<div class="shell">', '<div class="shell" style="--nav-width:228px;--panel-width:360px;--splitter-width:16px;--conversation-min-width:560px;--workspace-height:900px;height:900px"><div class="workspace-bar"></div>')
    .replace('<aside class="detail" id="detail">', '<div id="workspace-splitter" hidden></div><aside class="detail" id="detail" hidden>'));
  await sp.waitForTimeout(400);
  const track = () => sp.evaluate(() => getComputedStyle(document.querySelector(".shell")).gridTemplateColumns.split(" ").map(parseFloat));
  const closed = await track();
  await sp.evaluate(() => { document.getElementById("detail").hidden = false; document.getElementById("workspace-splitter").hidden = false; document.body.classList.add("with-detail"); document.body.dataset.workspace = "split"; });
  await sp.waitForTimeout(120);
  const mid = await track();
  const midPanel = await sp.evaluate(() => document.getElementById("detail").getBoundingClientRect().width);
  await sp.waitForTimeout(900);
  const open = await track();
  check("closed, the shell keeps the panel's columns at 0px", () => assert.deepEqual([closed.length, closed[2], closed[3]], [4, 0, 0], JSON.stringify(closed)));
  check("opening work grows the panel's column over time", () => assert.ok(mid.length === 4 && mid[3] > 0 && mid[3] < 360, JSON.stringify(mid)));
  check("the panel keeps its own width while its column grows", () => assert.equal(Math.round(midPanel), 360));
  check("open, the panel's column is the panel's width", () => assert.equal(Math.round(open[3]), 360, JSON.stringify(open)));
  // Close as app.js closePanel does: hide, then empty, in one task.
  await sp.evaluate(() => document.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })));
  await sp.evaluate(() => { const d = document.getElementById("detail"); d.hidden = true; d.innerHTML = ""; document.getElementById("workspace-splitter").hidden = true; document.body.classList.remove("with-detail"); document.body.dataset.workspace = "conversation"; });
  await sp.waitForTimeout(80);
  const ghost = await sp.evaluate(() => { const g = document.querySelector("aside.nova-detail-ghost"); return g ? { text: g.textContent.trim(), width: Math.round(g.getBoundingClientRect().width), ids: g.querySelectorAll("[id]").length } : null; });
  const closing = await track();
  await sp.waitForTimeout(1100);
  const gone = await sp.evaluate(() => !document.querySelector("aside.nova-detail-ghost"));
  check("closing leaves the panel's last frame sliding out where it was", () => assert.deepEqual(ghost, { text: "activity", width: 360, ids: 0 }));
  check("closing folds the panel's column over time", () => assert.ok(closing[3] > 0 && closing[3] < 360, JSON.stringify(closing)));
  check("the closed panel's last frame is gone once it has slid out", () => assert.ok(gone));
} finally {
  await browser.close();
}
if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
