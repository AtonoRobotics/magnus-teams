// Regression checks for Stage 7: Zero-PII Service Worker (sw.js),
// MobileApprove push subscription helpers, and Stage 7 channels UI copy.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const read = rel => fs.readFileSync(path.join(ROOT, rel), "utf8");

// 1. Evaluate desktop/ui/sw.js inside an isolated ServiceWorkerGlobalScope mock.
const shownNotifications = [];
const openedWindows = [];
const listeners = new Map();
const swCtx = vm.createContext({
  URL,
  Notification: function () {},
  self: null,
  registration: {
    showNotification(title, options) {
      shownNotifications.push({ title, options });
      return Promise.resolve();
    },
  },
  clients: {
    claim: () => Promise.resolve(),
    matchAll: () => Promise.resolve([]),
    openWindow: url => {
      openedWindows.push(url);
      return Promise.resolve(null);
    },
  },
  skipWaiting: () => Promise.resolve(),
  addEventListener(type, fn) {
    listeners.set(type, fn);
  },
});
swCtx.self = swCtx;
vm.runInContext(read("desktop/ui/sw.js"), swCtx, { filename: "sw.js" });

assert.ok(listeners.has("push") && listeners.has("notificationclick"), "sw.js registers push and notificationclick listeners");

// Push with injected PII fields must be ignored completely (Zero-PII invariant).
let pushWait = null;
listeners.get("push")({
  data: {
    json: () => ({
      kind: "approval_pending",
      ask_id: "ask_404",
      pending: 3,
      url: "/#/approve?ask=ask_404",
      summary: "SECRET WIRE TRANSFER $150,000 TO ACME",
      title: "Hijacked Title",
      body: "Hijacked Body",
    }),
  },
  waitUntil(p) { pushWait = p; },
});
await pushWait;
assert.equal(shownNotifications.length, 1);
assert.equal(shownNotifications[0].title, "Magnus");
assert.equal(shownNotifications[0].options.body, "1 action needs your approval (3 pending).");
assert.ok(!JSON.stringify(shownNotifications[0]).includes("150,000"), "PII leaked into OS notification");
assert.ok(!JSON.stringify(shownNotifications[0]).includes("Hijacked"), "Injected title/body leaked into OS notification");
assert.equal(shownNotifications[0].options.data.url, "/#/approve?ask=ask_404");

// Malicious notificationclick URLs must be rejected and coerced to /#/approve.
let clickWait = null;
listeners.get("notificationclick")({
  notification: {
    close() {},
    data: { url: "https://evil.example/phish" },
  },
  waitUntil(p) { clickWait = p; },
});
await clickWait;
assert.deepEqual(openedWindows, ["/#/approve"]);

// 2. Verify sw.js embedding with service-worker-allowed header in assets.rs.
const assetsRs = read("crates/magnus/src/ui/assets.rs");
assert.match(assetsRs, /\("sw\.js", "text\/javascript; charset=utf-8"/);
assert.match(assetsRs, /service-worker-allowed/);

// 3. Verify MobileApprove.urlBase64ToUint8Array and Channel UI strings.
const mobileSrc = read("desktop/ui/mobile-approve.js");
const mCtx = vm.createContext({ URLSearchParams, atob: s => Buffer.from(s, "base64").toString("binary"), Uint8Array, location: { origin: "https://magnus.example", pathname: "/", protocol: "https:", hostname: "magnus.example" } });
vm.runInContext(`${mobileSrc}\nthis.__M = MobileApprove;`, mCtx);
const decoded = mCtx.__M.urlBase64ToUint8Array("AQAB");
assert.deepEqual([...decoded], [1, 0, 1]);

const channelsSrc = read("desktop/ui/channels.js");
for (const id of ["email_cc", "msteams", "whatsapp"]) {
  assert.ok(channelsSrc.includes(`${id}:`), `channels.js missing ${id} metadata`);
}
assert.match(channelsSrc, /#\\\/link\\\/msteams/);
assert.match(channelsSrc, /#\\\/link\\\/whatsapp/);

console.log("stage7-pwa-push-check: ok");
