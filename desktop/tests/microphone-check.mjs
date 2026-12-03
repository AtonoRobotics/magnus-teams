// The microphone's refusals say which switch is off and where, on each
// system, instead of only that it failed (desktop/ui/microphone.js).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "../ui/microphone.js"), "utf8");

/** The message opening the microphone gives, on a system refusing it with `name`. */
async function refused(userAgent, name) {
  const mediaDevices = name === null ? undefined : { getUserMedia: async () => { throw Object.assign(new Error("x"), { name }); } };
  const ctx = vm.createContext({ navigator: { userAgent, mediaDevices } });
  vm.runInContext(`${source}\nthis.Microphone = Microphone;`, ctx);
  try { await ctx.Microphone.open(); } catch (err) { return err.message; }
  return "";
}

const windows = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Edg/131.0";
const mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605.1.15";
assert.match(await refused(windows, "NotAllowedError"), /off for this app.*Windows Settings, Privacy & security, Microphone/);
assert.match(await refused(windows, "NotReadableError"), /another app has the microphone.*Windows Settings/);
assert.match(await refused(mac, "NotAllowedError"), /System Settings, Privacy & Security, Microphone/);
assert.match(await refused(windows, "NotFoundError"), /no microphone it can use/);
assert.match(await refused(windows, null), /no microphone on this system/);

const ctx = vm.createContext({ navigator: { userAgent: windows, mediaDevices: { getUserMedia: async c => ({ asked: c }) } } });
vm.runInContext(`${source}\nthis.Microphone = Microphone;`, ctx);
assert.equal(JSON.stringify((await ctx.Microphone.open({ echoCancellation: true })).asked), JSON.stringify({ audio: { echoCancellation: true } }), "the constraints asked for reach the system");
console.log("microphone-check: ok");
