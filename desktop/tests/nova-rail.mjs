// Nova's rail (decisions/2026-11-21-aurora-rail.md), in the real app:
// - the navigation is a rail of icons: the avatar, then New chat and
//   Projects; at its foot Conversations, the row of Approvals, Briefing,
//   Explore, Apps and Trash, then Search and Settings
//   (decisions/2026-11-28-chat-first-navigation.md,
//   2026-11-26-nova-has-one-top-bar.md); the tree, the old collapse control
//   and the open sidebar's own collapse are not on it;
// - Conversations, or Ctrl+B, opens the full sidebar beside the stage,
//   which moves over for it (decisions/2026-11-26-nova-has-one-top-bar.md);
//   it stays when a conversation is picked and after a reload, and its
//   header's collapse, or Ctrl+B, puts the rail back;
// - its rows take the room their words need;
// - another style keeps the navigation as it was, and a narrow window its
//   drawer.
//
// MAGNUS_URL, MAGNUS_PASSWORD  the server and alice's password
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
const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
/** The rail's width: a 60px column (Nova spec 4.1, nova-shell.css). */
const RAIL_PX = 60;
/** The docked sidebar's width: the expanded navigation's (theme.js). */
const SIDEBAR_PX = 216;
/** @type {string[]} */
const errors = [];
page.on("pageerror", e => errors.push(e.message));
const shots = process.env.MAGNUS_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const shot = async (/** @type {string} */ name) => { if (shots) await page.screenshot({ path: join(shots, `rail-${name}.png`) }); };
const until = async (/** @type {() => boolean} */ fn, what = "UI condition") => {
  const end = Date.now() + 15000;
  while (Date.now() < end) { if (await page.evaluate(fn)) return; await page.waitForTimeout(40); }
  throw Error(`${what} timed out`);
};
const state = () => page.evaluate(() => {
  const nav = /** @type {HTMLElement} */ (document.querySelector("nav.side"));
  const d = /** @type {HTMLDialogElement} */ (document.querySelector("#navigation-drawer"));
  return {
    navigation: document.body.dataset.navigation,
    inDrawer: !!d.contains(nav),
    drawerOpen: d.open,
    drawer: d.open ? d.getBoundingClientRect().toJSON() : null,
    navWidth: nav.getBoundingClientRect().width,
    mainLeft: /** @type {HTMLElement} */ (document.querySelector("#main")).getBoundingClientRect().left,
    focus: /** @type {HTMLElement} */ (document.activeElement)?.getAttribute("aria-label") || document.activeElement?.tagName,
    sidebar: Theme.prefs().sidebar,
    hash: location.hash,
  };
});
/** Once the navigation's column has finished moving to its width. */
const settled = (/** @type {number} */ w, /** @type {string} */ what) => until(new Function(`return Math.abs(document.querySelector("nav.side").getBoundingClientRect().width - ${w}) < 0.01;`), what);
/** What the rail shows, top to bottom, by name. */
const rail = () => page.evaluate(() => {
  const nav = /** @type {HTMLElement} */ (document.querySelector("nav.side"));
  const shown = (/** @type {Element} */ el) => { const r = el.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden"; };
  return [...nav.querySelectorAll("a, button, .brand .logo")].filter(shown)
    .map(el => ({ name: el.matches(".logo") ? "avatar" : el.getAttribute("aria-label") || el.textContent?.trim() || "", y: Math.round(el.getBoundingClientRect().top) }))
    .sort((a, b) => a.y - b.y);
});

try {
  await page.goto(process.env.MAGNUS_URL || "");
  await page.getByLabel("Username").fill("alice");
  await page.getByLabel("Password").fill(process.env.MAGNUS_PASSWORD || "");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.locator("#msg").waitFor();
  await page.evaluate(() => Theme.set({ style: "nova", mode: "dark", motion: "full" }));
  await until(() => document.body.dataset.navigation === "compact", "the rail");
  await settled(RAIL_PX, "the rail's width");

  // 1. The rail.
  let s = await state();
  assert.equal(s.navWidth, RAIL_PX, `the rail is the compact width: ${JSON.stringify(s)}`);
  const items = await rail();
  const names = items.map(i => i.name);
  const at = (/** @type {string} */ n) => names.indexOf(n);
  const order = ["avatar", "New chat", "Projects", "Conversations", "Explore", "Trash", "Search conversations, tasks and files", "Settings"];
  for (const n of order) assert.ok(at(n) >= 0, `the rail shows ${n}: ${JSON.stringify(names)}`);
  assert.ok(order.every((n, i) => i === 0 || at(order[i - 1]) < at(n)), `the rail's order: ${JSON.stringify(names)}`);
  for (const n of ["Projects and conversations", "Collapse navigation", "Expand navigation", "Pin the sidebar", "Collapse the sidebar"]) assert.ok(at(n) < 0, `the rail has no ${n}: ${JSON.stringify(names)}`);
  assert.ok(items[items.length - 1].name === "Settings" && items[items.length - 1].y > 640, `Settings is at the rail's foot: ${JSON.stringify(items)}`);
  await shot("1-rail");

  // 2. Conversations opens the full sidebar beside the stage, which makes
  //    room for it, rather than over it (2026-11-26-nova-has-one-top-bar).
  const before = s.mainLeft;
  await page.getByRole("button", { name: "Conversations", exact: true }).click();
  await until(() => document.body.dataset.navigation === "expanded", "the sidebar opening");
  await settled(SIDEBAR_PX, "the sidebar's width");
  s = await state();
  assert.ok(s.sidebar === "pinned" && !s.inDrawer && !s.drawerOpen, `the full sidebar is beside the stage, not in a slide-out: ${JSON.stringify(s)}`);
  assert.equal(s.mainLeft, before + SIDEBAR_PX - RAIL_PX, "the stage moves over to make room for it");
  assert.ok(await page.locator("nav.side .nav-tree a.conv").first().isVisible(), "its conversations are listed");
  assert.ok(await page.locator("#navigation-flyout").isHidden(), "the old flyout stays shut");
  await shot("2-docked");

  // Its rows take the room their words need.
  const rows = await page.evaluate(() => {
    const convs = [...document.querySelectorAll("nav.side .nav-tree a.conv")].map(a => a.getBoundingClientRect());
    return { heights: convs.map(r => r.height), gaps: convs.slice(1).map((r, i) => Math.round(r.top - convs[i].bottom)) };
  });
  assert.ok(rows.heights.every(h => h <= 30), `a conversation's row is no taller than it needs: ${JSON.stringify(rows)}`);
  assert.ok(rows.gaps.every(g => g <= 2), `rows sit close: ${JSON.stringify(rows)}`);

  // 3. Picking a conversation opens it, and the sidebar stays beside it.
  const pick = page.locator("nav.side .nav-tree a.conv").first();
  const href = await pick.getAttribute("href");
  await pick.click();
  await until(new Function(`return location.hash === ${JSON.stringify(href)};`), "the pick opening");
  s = await state();
  assert.ok(s.navigation === "expanded" && s.navWidth === SIDEBAR_PX, `the sidebar stays after a pick: ${JSON.stringify(s)}`);

  // 4. It stays through a reload; its header's collapse puts the rail back,
  //    the focus on Conversations.
  await page.reload();
  await page.locator("#msg").waitFor();
  await until(() => document.body.dataset.navigation === "expanded", "the sidebar after a reload");
  await page.getByRole("button", { name: "Collapse the sidebar", exact: true }).click();
  await until(() => document.body.dataset.navigation === "compact", "collapsing");
  await settled(RAIL_PX, "the rail after collapsing");
  s = await state();
  assert.ok(s.sidebar === "rail" && s.navWidth === RAIL_PX && s.mainLeft === before, `the rail again: ${JSON.stringify(s)}`);
  await until(() => document.activeElement?.getAttribute("aria-label") === "Conversations", "the focus back on Conversations");

  // 5. Ctrl+B opens it and closes it again.
  await page.keyboard.press("Control+b");
  await until(() => document.body.dataset.navigation === "expanded", "Ctrl+B");
  await settled(SIDEBAR_PX, "the sidebar after Ctrl+B");
  await page.keyboard.press("Control+b");
  await until(() => document.body.dataset.navigation === "compact", "Ctrl+B again");
  await settled(RAIL_PX, "the rail after Ctrl+B again");
  assert.equal((await state()).sidebar, "rail");
  await shot("3-rail-again");

  // The avatar stands for Magnus at the rail's top and in a new conversation
  // (nova-avatar.js).
  await page.evaluate(() => { location.hash = "#/chat/new"; });
  await page.locator(".hello-head .nova-avatar-hero").waitFor();
  assert.ok(await page.locator("nav.side .nova-avatar-nav").isVisible(), "the avatar is at the rail's top");
  assert.match(await page.locator(".nova-avatar-hero").getAttribute("aria-label") || "", /^Magnus is /);
  const top = await page.evaluate(() => { const t = document.querySelector(".hello-head")?.closest(".thread"), a = document.querySelector(".nova-avatar-hero"); return { scroll: t?.scrollTop, seen: !!a && a.getBoundingClientRect().top >= (t?.getBoundingClientRect().top || 0) }; });
  assert.deepEqual(top, { scroll: 0, seen: true }, "a new conversation opens at its top, with Magnus in view");
  await page.waitForTimeout(700);
  await shot("4-new");

  // 7. Another style keeps the navigation as it was.
  await page.evaluate(() => Theme.set({ style: "classic" }));
  await until(() => document.body.dataset.navigation === "expanded", "another style");
  assert.ok(await page.getByRole("button", { name: "Collapse navigation", exact: true }).isVisible(), "its collapse control");
  assert.ok(await page.locator(".nova-rail-open, .nova-rail-pin").evaluateAll(els => els.every(el => !(/** @type {HTMLElement} */ (el).offsetParent))), "no rail controls");
  await page.keyboard.press("Control+b");
  await page.waitForTimeout(120);
  assert.equal((await state()).drawerOpen, false, "Ctrl+B is Nova's");

  // 8. A narrow window keeps its drawer in Nova.
  await page.evaluate(() => Theme.set({ style: "nova" }));
  await page.setViewportSize({ width: 390, height: 844 });
  await until(() => document.body.dataset.navigation === "drawer", "the narrow window");
  await page.getByRole("button", { name: "Open navigation", exact: true }).click();
  await until(() => /** @type {HTMLDialogElement} */ (document.querySelector("#navigation-drawer")).open, "the narrow drawer");
  assert.ok(await page.locator("#navigation-drawer .nova-rail-pin").isHidden(), "no pin in the narrow drawer");
  await page.keyboard.press("Escape");

  assert.deepEqual(errors, []);
  console.log("nova rail: rail, docked sidebar, pick, reload, collapse, Ctrl+B, density, other style, narrow window passed");
} finally {
  await browser.close();
}
