// The onboarding flow and the You page in the real app, in both modes and
// at phone width (decisions/2026-11-28-onboarding-flow-built.md):
// - a newcomer sees the flow once, as a full window, with each screen's
//   headline, and nothing wider than the window;
// - Finish setup lands in a conversation;
// - the You page lists its sections in order, Magnus noticed first.
// Each screen is saved to MAGNUS_SHOTS.
//
// MAGNUS_URL, MAGNUS_PASSWORD  the server and carol's password
// MAGNUS_CHROMIUM              Chrome to drive
// MAGNUS_SHOTS                 where to save the screenshots, if set
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync } from "node:fs";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const { chromium } = createRequire(import.meta.url)(join(root, "browser/node_modules/playwright-core"));
const browser = await chromium.launch({ executablePath: process.env.MAGNUS_CHROMIUM, args: ["--no-sandbox", "--disable-dev-shm-usage"] });
const page = await browser.newPage({ viewport: { width: 1344, height: 860 } });
const errors = [];
page.on("pageerror", e => errors.push(String(e)));
const shots = process.env.MAGNUS_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const failures = [];
const check = (/** @type {string} */ what, /** @type {() => void} */ fn) => { try { fn(); console.log(`ok - ${what}`); } catch (e) { failures.push(`${what}: ${/** @type {Error} */ (e).message}`); } };
const shot = async (/** @type {string} */ name) => { if (shots) await page.screenshot({ path: join(shots, `${name}.png`) }); };

// carol is a member: Your company is an admin's or owner's screen, so she does not see it.
const HEADLINES = ["Connect your work.", "About you.", "Reach Magnus anywhere.", "How you work.", "Let Magnus get to work."];
const SECTIONS = ["Magnus noticed", "About you", "How you work", "How to reach you", "Connected accounts", "What Magnus remembers", "Your routines"];

/** What the flow shows now, measured. */
const measure = () => page.evaluate(() => {
  const d = document.querySelector("#onboarding");
  const r = d?.getBoundingClientRect();
  const buttons = [...(d?.querySelectorAll("button") || [])].filter(b => b.getClientRects().length).map(b => Math.round(b.getBoundingClientRect().height));
  return { open: !!d?.hasAttribute("open"), w: Math.round(r?.width || 0), h: Math.round(r?.height || 0), vw: innerWidth, vh: innerHeight,
    headline: d?.querySelector(".onb-lead h1")?.textContent || "", wide: d ? d.scrollWidth > d.clientWidth + 1 : true, smallest: Math.min(...buttons) };
});

/** Ideas to show the last screen with, as the server sends them. */
const IDEAS = [
  { id: "shot-1", kind: "suggestion", status: "open", can_respond: true, created_at: "2026-11-28T09:00:00Z", summary: "Morning inbox triage", details: { title: "Morning inbox triage", daily_at: "07:45", plan: "Sort overnight mail and draft replies" } },
  { id: "shot-2", kind: "suggestion", status: "open", can_respond: true, created_at: "2026-11-28T08:00:00Z", summary: "Weekly supplier chase", details: { title: "Weekly supplier chase", every_minutes: 10080, plan: "Chase suppliers who owe a quote" } },
  { id: "shot-3", kind: "suggestion", status: "open", can_respond: true, created_at: "2026-11-28T07:00:00Z", summary: "Reply to Acme about the late order", details: { title: "Reply to Acme about the late order", plan: "Draft a reply with the new delivery date" } },
];

try {
  await page.goto(process.env.MAGNUS_URL || "");
  await page.getByLabel("Username").fill("carol");
  await page.getByLabel("Password").fill(process.env.MAGNUS_PASSWORD || "");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.locator("#onboarding[open]").waitFor({ timeout: 20000 });
  check("a newcomer sees the flow at first sign-in", () => assert.ok(true));
  for (const mode of ["dark", "light"]) {
    await page.evaluate(m => Theme.set({ style: "nova", mode: m, motion: "reduced", sidebar: "rail" }), mode);
    if (mode === "light") await page.evaluate(() => Onboarding.open());
    await page.waitForTimeout(600);
    for (let n = 0; n < HEADLINES.length; n++) {
      if (n === 3) {
        await shot(`onboarding-${mode}-4-empty`);
        await page.evaluate(ideas => { App.inbox = [...ideas, ...(App.inbox || [])]; window.dispatchEvent(new CustomEvent("magnus-render")); }, IDEAS);
        await page.waitForTimeout(300);
      }
      const m = await measure();
      await shot(`onboarding-${mode}-${n + 1}`);
      check(`${mode}: screen ${n + 1} is a full window with its headline`, () => assert.ok(m.open && m.w === m.vw && m.h === m.vh && m.headline === HEADLINES[n] && !m.wide && m.smallest >= 32, JSON.stringify(m)));
      if (n < HEADLINES.length - 1) await page.locator("#onboarding [data-onb-next]").click();
      await page.waitForTimeout(400);
    }
    const grouped = await page.evaluate(() => [...document.querySelectorAll("#onboarding .onb-group")].map(h => h.textContent));
    check(`${mode}: ideas grouped`, () => assert.deepEqual(grouped, ["Keep running", "Hand off now"]));
    await page.evaluate(() => { App.inbox = (App.inbox || []).filter(i => !String(i.id).startsWith("shot-")); });
    await page.locator("#onboarding [data-onb-finish]").click();
    await page.waitForTimeout(1200);
    const after = await page.evaluate(() => ({ open: !!document.querySelector("#onboarding[open]"), hash: location.hash }));
    check(`${mode}: Finish setup lands in a conversation`, () => assert.ok(!after.open && /^#\/chat\//.test(after.hash), JSON.stringify(after)));

    // The You page, with a proposal shown as the server sends one.
    await page.evaluate(() => {
      const real = Server.call;
      // @ts-ignore: the screenshot's own answers for what this server lacks yet
      Server.call = (method, path, body, opts) => path === "/v1/memory/noticed" ? Promise.resolve({ noticed: [{ id: "n1", kind: "role", statement: "You look after supplier invoices", sources: [{ handle: "m1", label: "Mail to Acme, 3 Nov", quote: "I'll pay the invoice on Friday." }, { handle: "m2", label: "Mail to Brio, 12 Nov", quote: "Sending the purchase order now." }], at: new Date().toISOString() }] })
        : path === "/v1/onboarding" ? Promise.resolve({ welcome_thread: null, discovery: "running" }) : real(method, path, body, opts);
      location.hash = "#/you";
    });
    await page.waitForTimeout(1500);
    const you = await page.evaluate(() => ({ heads: [...document.querySelectorAll(".you-page h2")].map(h => h.textContent), wide: document.documentElement.scrollWidth > innerWidth + 1 }));
    await shot(`you-${mode}`);
    await page.evaluate(() => { const m = document.querySelector("#main"); if (m) m.scrollTop = m.scrollHeight; });
    await page.waitForTimeout(200);
    await shot(`you-${mode}-end`);
    check(`${mode}: the You page's sections, Magnus noticed first`, () => assert.ok(JSON.stringify(you.heads) === JSON.stringify(SECTIONS) && !you.wide, JSON.stringify(you)));
    await page.evaluate(() => { location.hash = "#/chat/new"; });
    await page.waitForTimeout(800);
  }

  // A phone: one column, nothing wider than the screen.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => Onboarding.open());
  await page.waitForTimeout(600);
  const phone = await measure();
  await shot("onboarding-phone-1");
  check("phone: the flow fits the screen", () => assert.ok(phone.open && !phone.wide && phone.headline === HEADLINES[0], JSON.stringify(phone)));
  await page.locator("#onboarding [data-onb-next]").click();
  await page.waitForTimeout(400);
  await shot("onboarding-phone-2");
  await page.locator("#onboarding [data-onb-close]").click();
  await page.evaluate(() => { location.hash = "#/you"; });
  await page.waitForTimeout(1500);
  await shot("you-phone");
  check("no page errors", () => assert.deepEqual(errors, []));
} finally {
  await browser.close();
}
if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
console.log("onboarding screens ok");
