// Regressions from the review of master's workspace (2026-10-31), in a real
// browser (tests/scratch/tests/workspace_review.rs sets the server up):
// - a card shown in two places keeps the focus and the words in the copy
//   being typed in when the other copy is redrawn;
// - a decision on an app's card in Approvals is sent once;
// - every conversation in a project sits under it;
// - backups on the server's own disk are said to be there, in Admin >
//   Operations;
// - after a sign-out, the next person's Files are not filtered by the last
//   person's search.
//
// MAGNUS_URL; MAGNUS_PERSON, MAGNUS_PASSWORD (the owner); MAGNUS_OTHER,
// MAGNUS_OTHER_PASSWORD (another person); MAGNUS_ITEM (an open app_tools
// card); MAGNUS_PROJECT_THREADS (conversations in the owner's project);
// MAGNUS_OTHER_FILE (a file of the other person's); MAGNUS_CHROMIUM.
import { createRequire } from "node:module";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "../..");
const { chromium } = createRequire(import.meta.url)(join(root, "browser/node_modules/playwright-core"));
const env = k => { const v = process.env[k]; if (!v) { console.error(`${k} is not set`); process.exit(2); } return v; };
const [base, person, password, other, otherPassword, item, threads, otherFile] =
  ["MAGNUS_URL", "MAGNUS_PERSON", "MAGNUS_PASSWORD", "MAGNUS_OTHER", "MAGNUS_OTHER_PASSWORD", "MAGNUS_ITEM", "MAGNUS_PROJECT_THREADS", "MAGNUS_OTHER_FILE"].map(env);

const browser = await chromium.launch({ executablePath: env("MAGNUS_CHROMIUM"), args: ["--no-sandbox", "--disable-dev-shm-usage"] });
const page = await browser.newPage({ viewport: { width: 1280, height: 860 } });
const errors = [];
page.on("pageerror", e => errors.push(String(e)));
const T = 60_000;
const step = async (name, f) => {
  try { await f(); console.log(`ok   ${name}`); }
  catch (e) { console.error(`FAIL ${name}: ${e.message}`); await browser.close(); process.exit(1); }
};
const signIn = async (who, pw) => {
  await page.getByLabel("Username").fill(who);
  await page.getByLabel("Password").fill(pw);
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("link", { name: /^Approvals/ }).waitFor({ timeout: T });
};
// Settings is a dialog whose sections, Admin's among them, are its nav's
// buttons (decisions/2026-11-20-unified-settings-modal-and-reasoning-level.md).
const settings = async section => {
  await page.getByRole("link", { name: "Settings", exact: true }).first().click();
  await page.getByRole("navigation", { name: "Settings" }).getByRole("button", { name: section, exact: true }).click();
};
const closeSettings = async () => {
  await page.locator("#settings-modal [data-settings-done]").click();
  await page.locator("#settings-modal").waitFor({ state: "detached", timeout: T });
};

await step("sign in", async () => { await page.goto(base); await signIn(person, password); });

await step("a card's other copy, redrawn, leaves the one being typed in alone", async () => {
  const r = await page.evaluate(() => {
    const a = document.createElement("div"), b = document.createElement("div");
    document.body.append(a, b);
    const card = extra => `<textarea data-draft="ans-review-test"></textarea>${extra}`;
    paint(a, card("")); paint(b, card(""));
    const typed = a.querySelector("textarea");
    typed.focus(); typed.value = "half an answer";
    paint(b, card("<p>a minute later</p>"));
    const out = { focused: document.activeElement === typed, value: typed.value };
    paint(a, card("<p>redrawn</p>"));
    out.kept = a.querySelector("textarea").value;
    out.stillFocused = document.activeElement === a.querySelector("textarea");
    a.remove(); b.remove();
    return out;
  });
  if (!r.focused) throw new Error("redrawing the other copy took the focus from the one being typed in");
  if (r.kept !== "half an answer" || !r.stillFocused) throw new Error(`the words being typed were lost on a redraw: ${JSON.stringify(r)}`);
});

// The sidebar lists each project with its chats under it, not again in
// Recents; Nova's rail opens it from Conversations
// (the 2026-11-21 rail decision in decisions/).
await step("every conversation in a project sits under it", async () => {
  await page.getByRole("button", { name: "Conversations", exact: true }).click();
  const toggle = page.locator("nav.side .nav-project-toggle").first();
  if (await toggle.getAttribute("aria-expanded") !== "true") await toggle.click();
  const chats = page.locator('nav.side .nav-project-chats a.conv[href^="#/chat/"]');
  await chats.first().waitFor({ timeout: T });
  const nested = await chats.count();
  if (nested !== Number(threads)) throw new Error(`${nested} of the project's ${threads} conversations sit under it`);
  const hrefs = await chats.evaluateAll(els => els.map(a => a.getAttribute("href")));
  const recents = await page.locator('nav.side [aria-label="Recents"] a.conv').evaluateAll(els => els.map(a => a.getAttribute("href")));
  const again = hrefs.filter(h => recents.includes(h));
  if (again.length) throw new Error(`${again.length} of the project's conversations are in Recents too`);
  await page.keyboard.press("Escape");
});

// Backups are administration (decisions/2026-11-26-admin-lives-in-settings.md).
await step("backups on the server's own disk are said to be there", async () => {
  await settings("Operations");
  await page.locator("[data-ops-backups]", { hasText: "on this server's disk only" }).waitFor({ timeout: T });
  await closeSettings();
});

// An app's card is a decision, in Approvals.
await step("a decision on an app's card in Approvals is sent once", async () => {
  const sent = [];
  page.on("request", r => { if (r.method() === "POST" && r.url().endsWith(`/v1/inbox/${item}`)) sent.push(r.url()); });
  await page.getByRole("link", { name: /^Approvals/ }).click();
  await page.locator(`button[data-item="${item}"][data-decision="keep"]`).first().click();
  await page.waitForTimeout(2000);
  if (sent.length !== 1) throw new Error(`the decision was sent ${sent.length} times`);
  if (await page.getByText("already decided").count()) throw new Error("the person was told it was already decided");
});

// Files is a tab of the panel, at #/files, with no place in Nova's rail; Sign
// out is in Settings > Account & Privacy.
const files = () => page.evaluate(() => { location.hash = "#/files"; });
await step("the next person's Files are theirs, unfiltered", async () => {
  await files();
  await page.locator("#lq").fill("no-such-file-anywhere");
  await page.getByText("No file matches.").waitFor({ timeout: T });
  await settings("Account & Privacy");
  await page.locator("#settings-modal [data-act=sign-out]").click();
  await signIn(other, otherPassword);
  await files();
  await page.locator("[data-lib-file]", { hasText: otherFile }).waitFor({ timeout: T });
});

if (errors.length) { console.error(`FAIL page errors: ${errors.join("; ")}`); process.exit(1); }
await browser.close();
console.log("workspace review done");
