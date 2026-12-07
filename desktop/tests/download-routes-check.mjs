// Every download the app offers is a route the app's native side fetches as
// a file (desktop/src-tauri/src/files.rs). A document's Word download said
// "not a file" (owner, 2026-12-06): its route was never added there.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const ui = new URL("../ui/", import.meta.url);
const rust = readFileSync(new URL("../src-tauri/src/files.rs", import.meta.url), "utf8");
const heads = new Set();
for (const f of readdirSync(ui).filter(n => n.endsWith(".js"))) {
  for (const m of readFileSync(new URL(f, ui), "utf8").matchAll(/Magnus\.download\(`\/v1\/([a-z-]+)/g)) heads.add(`${m[1]} (${f})`);
}
assert.ok(heads.size > 5, "the downloads are found");
for (const h of heads) {
  const seg = h.split(" ")[0];
  assert.ok(rust.includes(`== "${seg}"`), `files.rs fetches /v1/${seg}/… as a file: ${h}`);
}
console.log(`download-routes-check: ok (${heads.size})`);
