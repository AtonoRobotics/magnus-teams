// Fast-tier tests for UserAvatar and unified Stage + Canvas.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);
const ctx = { esc, enc: encodeURIComponent };
vm.createContext(ctx);
vm.runInContext(readFileSync(join(here, "../ui/user-avatar.js"), "utf8") + "\nthis.UserAvatar = UserAvatar;", ctx);
const { UserAvatar } = /** @type {any} */ (ctx);

// 1. UserAvatar: default initials, preset, and photo.
assert.match(UserAvatar.html("Bob Martinez", { kind: "default" }), />BM</);
assert.match(UserAvatar.html("Alice Chen", { kind: "preset", id: "aurora-emerald" }), /is-preset[^>]*#34D399/, "a preset an old profile names by its old id");
assert.match(UserAvatar.html("Carol", { kind: "photo", blob_id: "img 1" }), /\/v1\/files\/img%201/);

const sharedJs = readFileSync(join(here, "../ui/shared.js"), "utf8");

// 2. #/shared/:ws mounts on the unified workspace shell (Stage + Canvas).
assert.match(sharedJs, /route\(\/\^#\\\/shared\\\/\(\[\^\/\]\+\)\(\\\/\.?\*\)\?\$\/,[\s\S]*?,\s*true\)/, "#/shared/:ws routes mount with workspace=true on the unified Stage + Canvas");

console.log("shared rooms check passed");
