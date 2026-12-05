// A connector's view on the server's view site (`[server] view_origin`) has
// an origin of its own: the chat writes to it at that origin alone and hears
// it from that origin alone. A view with an opaque origin is heard by its
// frame alone, as before.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const uiDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../ui");
const framesSrc = fs.readFileSync(path.join(uiDir, "composed-frames.js"), "utf8");
const start = framesSrc.indexOf("function hostAppView(");
const end = framesSrc.indexOf("\n}\n", start);
assert.ok(start >= 0 && end > start, "composed-frames.js has no hostAppView");
const hostAppViewSrc = framesSrc.slice(start, end + 2);

/** A chat page with one view frame; what the frame was sent, and how. */
function host(/** @type {string | null} */ origin) {
  /** @type {Record<string, Function[]>} */
  const listeners = {};
  /** @type {{ data: any, target: string }[]} */
  const sent = [];
  const view = { postMessage: (/** @type {any} */ data, /** @type {string} */ target) => sent.push({ data, target }) };
  const frame = { isConnected: true, contentWindow: view, style: {}, addEventListener() {} };
  const ctx = vm.createContext({
    window: { addEventListener: (/** @type {string} */ k, /** @type {Function} */ f) => (listeners[k] ||= []).push(f), removeEventListener() {}, Theme: { look: { mode: "light" } } },
    navigator: { language: "en" },
    Magnus: { kind: "web" },
    HtmlFrame: { MAX_INLINE_HEIGHT_PX: 600, clampHeight: (/** @type {number} */ h) => h },
    document: { createElement: () => ({}) },
  });
  vm.runInContext(`${hostAppViewSrc}; this.hostAppView = hostAppView;`, ctx);
  ctx.hostAppView(frame, "run.view_1", { input: { q: 1 }, text: "done" }, origin);
  const say = (/** @type {string} */ from, /** @type {any} */ data, source = view) => listeners.message.forEach(f => f({ source, origin: from, data }));
  return { sent, say, view };
}

const site = "https://0123456789abcdef.magnusviews.example";
{
  const { sent, say } = host(site);
  say("https://evil.example", { jsonrpc: "2.0", id: 1, method: "ui/initialize", params: {} });
  assert.equal(sent.length, 0, "a message from another origin was answered");
  say(site, { jsonrpc: "2.0", id: 2, method: "ui/initialize", params: { protocolVersion: "x" } });
  assert.equal(sent.length, 1, "the view's own message was not answered");
  assert.equal(sent[0].target, site, "the answer was not written to the view's origin alone");
  assert.equal(sent[0].data.id, 2);
}
{
  // An opaque origin has no name to write to: the frame alone is heard.
  const { sent, say } = host(null);
  say("null", { jsonrpc: "2.0", id: 1, method: "ui/initialize", params: {} }, /** @type {any} */ ({}));
  assert.equal(sent.length, 0, "a message from another window was answered");
  say("null", { jsonrpc: "2.0", id: 2, method: "ui/initialize", params: {} });
  assert.equal(sent.length, 1);
  assert.equal(sent[0].target, "*");
}
// A view's own origin is never the chat's, and only then is it let keep one.
assert.match(framesSrc, /origin === location\.origin\) return say\(/, "a view on Magnus's own origin is drawn");
assert.match(framesSrc, /origin \? "allow-scripts allow-same-origin" : "allow-scripts"/, "a view is let keep an origin it was not given");
console.log("view origin check passed");
