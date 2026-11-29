// What Nova's browser checks put on their pages, taken from the app's own
// index.html, so a sheet merged or a script added reaches them without
// editing each check: every sheet the app loads, in its order, and the
// scripts a check names, in the app's order, with what they draw with and
// NovaCore before any Nova script, as every Nova script registers with it.
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

export const uiDir = join(dirname(fileURLToPath(import.meta.url)), "../ui");
export const read = (/** @type {string} */ name) => readFileSync(join(uiDir, name), "utf8");

const index = read("index.html");
const sheetNames = [...index.matchAll(/<link rel="stylesheet" href="([^"]+\.css)">/g)].map(m => m[1]);
const scriptNames = [...index.matchAll(/<script src="([^"]+\.js)"><\/script>/g)].map(m => m[1]);

/**
 * The app's sheets, joined for one <style>.
 * @param {Record<string, string>} [files] sheets used in place of desktop/ui's, by name
 */
export const sheets = (files = {}) => sheetNames.map(n => files[n] ?? read(n)).join("\n");

/** Scripts a Nova script draws with, split out of it. */
const NEEDS = { "nova-stage.js": ["nova-boxes.js", "nova-stage-view.js"] };

/**
 * The named scripts and what they draw with, as <script> tags in the app's
 * order, NovaCore first when any is Nova's.
 * @param {string[]} names
 * @param {Record<string, string>} [files] scripts used in place of desktop/ui's, by name
 */
export const scripts = (names, files = {}) => {
  for (const n of names) if (!scriptNames.includes(n)) throw new Error(`${n} is not a script the app loads`);
  const wanted = new Set(names.flatMap(n => [n, ...(NEEDS[n] || [])]));
  if (names.some(n => n.startsWith("nova"))) wanted.add("nova-core.js");
  return scriptNames.filter(n => wanted.has(n)).map(n => `<script>${files[n] ?? read(n)}</script>`).join("\n");
};

/**
 * The app's theme.js set to Nova, as the app runs it before any Nova script.
 * @param {{ mode?: string, motion?: string, background?: string }} [o]
 */
export const nova = (o = {}) => `<script>${read("theme.js")}</script><script>Theme.set(${JSON.stringify({ style: "nova", mode: "dark", motion: "full", background: "off", ...o })});</script>`;
