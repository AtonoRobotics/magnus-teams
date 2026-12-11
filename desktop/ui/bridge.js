// One frontend, two hosts. In the desktop app the Rust side holds the
// session token, pins the server's certificate and makes every request;
// this page never sees the token. In a browser served by the server the
// session is an HttpOnly cookie, and changes carry a header another site's
// page cannot set.
"use strict";

// Errors while the page's scripts load. A page with one did not load whole
// (0.2.6-test.380 stopped at a name used before its script, and showed an
// empty window), so it never tells the app it works (`pageWorks`), and the
// app installs a downloaded release on its own (update.rs, watch_page).
/** @type {string[]} */
const loadErrors = [];
{
  const record = (/** @type {any} */ e) => { loadErrors.push(String(e?.message || e?.reason || e)); };
  window.addEventListener("error", record);
  window.addEventListener("unhandledrejection", record);
  document.addEventListener("DOMContentLoaded", () => {
    window.removeEventListener("error", record);
    window.removeEventListener("unhandledrejection", record);
  }, { once: true });
}

class ApiError extends Error {
  constructor(status, message, body) { super(message); this.status = status; this.body = body; }
}

function errorOf(status, body) {
  const msg = (body && (body.error || body.message)) || (typeof body === "string" && body) || `request failed (${status})`;
  return new ApiError(status, msg, body);
}

const tauri = window.__TAURI__;

/** Speech from the server's voice as it arrives: 16-bit mono samples at
 * `rate`, read in order (`read` gives null at the end, with `error` set
 * when it broke off), and `stop` to have the server stop making it. */
class SoundStream {
  /** @param {() => void} stop */
  constructor(stop) {
    this.rate = 0;
    /** @type {?string} */
    this.error = null;
    this._stop = stop;
    /** @type {Uint8Array[]} */
    this._parts = [];
    this._ended = false;
    /** @type {?() => void} */
    this._wake = null;
  }
  /** @param {Uint8Array} bytes */
  push(bytes) { if (!this._ended) { this._parts.push(bytes); this._woken(); } }
  /** @param {?string} [error] */
  end(error) { if (this._ended) return; this._ended = true; this.error = error || null; this._woken(); }
  _woken() { const w = this._wake; this._wake = null; w?.(); }
  /** @returns {Promise<?Uint8Array>} */
  async read() {
    while (!this._parts.length && !this._ended) await new Promise(r => { this._wake = r; });
    return this._parts.shift() || null;
  }
  stop() { if (!this._ended) { this._parts = []; this.end(); this._stop(); } }
}

/** Base64 to bytes with a plain loop: Uint8Array.from with a mapping
 * function calls it once per byte, which a screen's chunks feel. */
function bytesOfB64(b64) {
  const s = atob(b64), out = new Uint8Array(s.length);
  for (let i = 0; i < s.length; i++) out[i] = s.charCodeAt(i);
  return out;
}

const appBridge = tauri && {
  kind: "app",
  // A shell command fails with a plain string; the page shows `e.message`.
  invoke: (cmd, args) => tauri.core.invoke(cmd, args || {}).catch(e => { throw e instanceof Error ? e : new Error(String(e)); }),
  async restore() { return this.invoke("restore"); },
  async connect(url) { return this.invoke("connect", { url }); },
  async trust(url, fingerprint) { return this.invoke("trust", { url, fingerprint }); },
  async signInMethod() { return this.invoke("sign_in_method"); },
  // Pair this computer for the public address. The key never comes back to the page.
  async pairDevice(publicUrl) { return this.invoke("pair_device", { publicUrl }); },
  // Resolves with who signed in, or { code_needed }, { browser },
  // { machine_code_needed } (the owner's backup while the provider is down)
  // or { must_choose } (a one-time password an admin set).
  async signIn(person, password, code, machineCode) { this._etags.clear(); return this.invoke("sign_in", { person, password, code: code || null, machineCode: machineCode || null }); },
  // Sign in through the identity provider in the person's own browser,
  // which comes back to this computer; resolves with who signed in.
  async providerSignIn(loginHint) { this._etags.clear(); return this.invoke("provider_sign_in", { loginHint: loginHint || null }); },
  async providerSignInCancel() { return this.invoke("provider_sign_in_cancel"); },
  async signOut() { this._etags.clear(); return this.invoke("sign_out"); },
  // Ask for a recovery email; the answer is the same whoever holds the address.
  async forgotPassword(email) { return this.invoke("forgot_password", { email }); },
  // Choose your own password with the one-time one an admin set.
  async choosePassword(person, password, newPassword) { return this.invoke("choose_password", { person, password, newPassword }); },
  _etags: new Map(),
  clearCache() { this._etags.clear(); },
  // A transport only: every status comes back as it is; server.js holds the error policy.
  async api(method, path, body) {
    const isGet = method === "GET" && (body === undefined || body === null);
    const cached = isGet ? this._etags.get(path) : null;
    const r = await this.invoke("api", { method, path, body: body === undefined ? null : body, etag: cached?.etag || null });
    if (r.status === 401) this._etags.clear();
    if (r.status === 304 && cached) return cached.data;
    if (r.status >= 400) throw errorOf(r.status, r.body);
    if (isGet && r.etag) this._etags.set(path, { etag: r.etag, data: r.body });
    return r.body;
  },
  events(onInvalidation, onState) {
    let closed = false;
    const unsubs = [];
    Promise.all([
      tauri.event.listen("events", e => {
        if (!closed && e.payload && Array.isArray(e.payload.domains) && e.payload.domains.length) onInvalidation?.(e.payload);
      }),
      tauri.event.listen("events-state", e => { if (!closed) onState?.(!!e.payload); }),
    ]).then(list => {
      if (closed) { list.forEach(u => u()); return; }
      unsubs.push(...list);
      this.invoke("events_start").catch(() => onState?.(false));
    });
    return {
      close: () => {
        closed = true;
        unsubs.splice(0).forEach(u => u());
        this.invoke("events_stop").catch(() => {});
        onState?.(false);
      },
    };
  },
  // One stream per task in the app, however many listeners follow it (the
  // chat and the side panel): a listener that joins late is sent what has
  // streamed so far, addressed to it alone (`listener`), and the stream
  // stops when its last listener leaves (desktop/src-tauri/src/live.rs).
  live(task, onText) {
    const listener = crypto.randomUUID();
    let stop = false, unlisten = null;
    if (typeof UIStore !== "undefined") UIStore.setLiveWriting(task, true);
    const mine = p => p.task === task && (!p.listener || p.listener === listener);
    // Listening first, so the catch-up sent on joining is not missed.
    tauri.event.listen("live", e => {
      if (stop || !mine(e.payload)) return;
      if (typeof UIStore !== "undefined") {
        if (e.payload.status || e.payload.status_line || e.payload.plan) {
          UIStore.setTask({ ...(UIStore.getTask(task) || { task_id: task }), ...e.payload, task_id: task });
        }
      }
      if (e.payload.text !== undefined) onText(e.payload.text);
    }).then(u => {
      unlisten = u;
      if (stop) return u();
      this.invoke("live_start", { task, listener }).catch(() => {});
    });
    return () => {
      stop = true;
      if (typeof UIStore !== "undefined") UIStore.setLiveWriting(task, false);
      if (unlisten) unlisten();
      this.invoke("live_stop", { task, listener }).catch(() => {});
    };
  },
  // The system's own notifications. The desktop app may always show them;
  // a click on one is the system's to handle.
  async notify(title, body) { return this.invoke("notify", { title, body }).catch(() => {}); },
  notifyPermission() { return "granted"; },
  async askToNotify() { return "granted"; },
  async speak(text) { return this.invoke("speak", { text }); },
  async stopSpeaking() { return this.invoke("stop_speaking").catch(() => {}); },
  // Magnus's voice as the server makes it, over a channel: a command's
  // answer cannot stream (desktop/src-tauri/src/voice.rs).
  async voice(text) {
    const id = crypto.randomUUID();
    const sound = new SoundStream(() => { this.invoke("voice_stop", { id }).catch(() => {}); });
    const channel = new tauri.core.Channel();
    channel.onmessage = m => (m instanceof ArrayBuffer ? sound.push(new Uint8Array(m)) : sound.end(m?.error));
    const r = await this.invoke("voice_start", { id, text, sound: channel });
    if (r.status !== 200) throw errorOf(r.status, r.error);
    sound.rate = r.rate;
    return sound;
  },
  async download(path, name) { return this.invoke("download", { path, name }); },
  async openExternal(url) { return this.invoke("open_url", { url }); },
  // App sign-ins come back to a loopback address on this computer.
  async loopbackOpen(redirect) { return this.invoke("loopback_open", { redirect: redirect || null }); },
  async loopbackWait() { return this.invoke("loopback_wait"); },
  async sandboxUrl(html) { return this.invoke("sandbox_frame", { html, csp: UiSpec.catalog?.html_csp || null }); },
  // A connector's view, served by the app under the policy the server keeps with it.
  // A view's page: on its own host when the server has a view site, else
  // served by the app under the same policy.
  async viewFrameUrl(id, view) {
    const f = await this.api("POST", `/v1/ui/apps/${encodeURIComponent(id)}/frame`, {});
    if (f.own_origin) return { url: f.url, ownOrigin: true };
    return { url: await this.invoke("sandbox_frame", { html: `<!doctype html>${view.html}`, csp: view.csp || UiSpec.catalog?.html_csp || null }), ownOrigin: false };
  },
  async putBytes(path, bytes) { let s = ""; for (const b of bytes) s += String.fromCharCode(b); return this.invoke("put_bytes", { path, dataB64: btoa(s) }); },
  async localState() { return this.invoke("local_state"); },
  async localStart(how) { return this.invoke("local_start", how); },
  async localPause(paused) { return this.invoke("local_pause", { paused }); },
  async localStop() { return this.invoke("local_stop"); },
  async pickFolder() { return this.invoke("pick_folder").catch(() => null); },
  async loginStart() { return this.invoke("login_start_state"); },
  async setLoginStart(on) { return this.invoke("login_start_set", { on }); },
  // This computer as the bridge to its programs names it: { id, name }.
  async desktopDevice() { return this.invoke("desktop_device"); },
  // Report this computer's programs again now, after a consent.
  async desktopRefresh() { return this.invoke("desktop_refresh").catch(() => {}); },
  // A takeover's screen, carried by the app so its pinned certificate applies.
  displayOpen(computer, ticket, prefix, onBytes, onEnd) {
    const handle = crypto.randomUUID();
    const off = [];
    const end = reason => { off.splice(0).forEach(u => u()); onEnd(reason); };
    // The app says with each chunk whether the server chose the deflated screen.
    let push = null;
    const take = p => {
      const bytes = bytesOfB64(p.b64);
      if (!p.z) return onBytes(bytes);
      push ||= Rfb.inflater(onBytes, reason => { this.invoke("display_close", { handle }).catch(() => {}); end(reason); });
      push(bytes);
    };
    tauri.event.listen("display-bytes", e => { if (e.payload.handle === handle) take(e.payload); }).then(u => off.push(u));
    tauri.event.listen("display-end", e => { if (e.payload.handle === handle) end(e.payload.reason); }).then(u => off.push(u));
    this.invoke("display_open", { handle, computer, ticket, prefix, deflate: Rfb.canInflate() }).catch(e => end(String(e)));
    return {
      send: bytes => { let s = ""; for (const b of bytes) s += String.fromCharCode(b); this.invoke("display_send", { handle, b64: btoa(s) }).catch(() => {}); },
      close: () => { off.splice(0).forEach(u => u()); this.invoke("display_close", { handle }).catch(() => {}); },
    };
  },
  async dataUrl(path, mediaType) { const file = await this.invoke("fetch_bytes", { path }); return `data:${mediaType || file.media_type};base64,${file.data_b64}`; },
  // The app's own updates, served by the server and signed with the release key.
  async updateState() { return this.invoke("update_state"); },
  async updateLook() { return this.invoke("update_look"); },
  async updateInstall() { return this.invoke("update_install"); },
  // The first screen is drawn: tell the app this page works, unless a
  // script failed while loading.
  pageWorks() { if (!loadErrors.length) this.invoke("page_works").catch(() => {}); },
  // `again`: also after it was shown once (for Settings).
  async whatsNew(again = false) { return this.invoke("whats_new", { again }); },
  onUpdateReady(fn) { tauri.event.listen("update-ready", e => fn(e.payload)); },
  async setBackground(dark) { return this.invoke("set_background", { dark }).catch(() => {}); },
  async systemLook() { return this.invoke("system_look").catch(() => ({})); },
};

const webBridge = {
  kind: "web",
  async restore() {
    const r = await fetch("/v1/me", { credentials: "same-origin" });
    // The server could not answer: the session cookie stands, so not sign-in.
    if (r.status >= 500) return { unavailable: (await r.json().catch(() => null))?.error || `The server answered ${r.status}.` };
    if (!r.ok) return null;
    return { person: await r.json(), server: location.origin };
  },
  async connect() { return { status: "trusted", url: location.origin }; },
  async trust() {},
  async signInMethod() { return this.api("GET", "/v1/sign-in"); },
  async signIn(person, password, code, machineCode) {
    this._etags.clear();
    try {
      return (await this.api("POST", "/v1/sign-in", { person, password, code: code || undefined, machine_code: machineCode || undefined })).person;
    } catch (e) {
      if (e.body?.code_needed || e.body?.browser || e.body?.machine_code_needed || e.body?.must_choose) return e.body;
      throw e;
    }
  },
  async deviceStart() { return this.api("POST", "/v1/sign-in/device", { client: "browser" }); },
  async devicePoll(flow) {
    const r = await fetch(`/v1/sign-in/device/${encodeURIComponent(flow)}`, { method: "POST", credentials: "same-origin", headers: { "x-magnus-client": "web" } });
    const body = await r.json().catch(() => null);
    if (r.status === 202) return { pending: true };
    if (!r.ok) throw errorOf(r.status, body);
    this._etags.clear();
    return { person: body.person };
  },
  async signOut() { this._etags.clear(); await this.api("POST", "/v1/sign-out", {}).catch(() => {}); },
  async forgotPassword(email) { return this.api("POST", "/v1/password-reset/request", { email }); },
  async choosePassword(person, password, newPassword) { return this.api("POST", "/v1/password", { person, password, new_password: newPassword }); },
  _etags: new Map(),
  clearCache() { this._etags.clear(); },
  async api(method, path, body) {
    const isGet = method === "GET" && (body === undefined || body === null);
    const cached = isGet ? this._etags.get(path) : null;
    const headers = { "x-magnus-client": "web" };
    if (cached?.etag) headers["if-none-match"] = cached.etag;
    const opts = { method, credentials: "same-origin", headers };
    if (body !== undefined && body !== null) { opts.headers["content-type"] = "application/json"; opts.body = JSON.stringify(body); }
    const r = await fetch(path, opts);
    if (r.status === 401) this._etags.clear();
    if (r.status === 304 && cached) return cached.data;
    const text = await r.text();
    let parsed = text;
    try { parsed = text ? JSON.parse(text) : null; } catch { /* plain text */ }
    if (!r.ok) throw errorOf(r.status, parsed);
    if (isGet) {
      const etag = r.headers?.get?.("etag");
      if (etag) this._etags.set(path, { etag, data: parsed });
    }
    return parsed;
  },
  live(task, onText) {
    const es = new EventSource(`/v1/tasks/${encodeURIComponent(task)}/live`);
    if (typeof UIStore !== "undefined") UIStore.setLiveWriting(task, true);
    es.onmessage = e => {
      try {
        const msg = JSON.parse(e.data);
        if (typeof UIStore !== "undefined") {
          if (msg.task && msg.task.id) UIStore.setTask(msg.task);
          else if (msg.status || msg.status_line || msg.plan) UIStore.setTask({ ...(UIStore.getTask(task) || { id: task }), ...msg, id: task });
        }
        if (msg.text !== undefined) onText(msg.text);
      } catch { /* ignore */ }
    };
    return () => {
      if (typeof UIStore !== "undefined") UIStore.setLiveWriting(task, false);
      es.close();
    };
  },
  // A browser shows the system's notifications only once the person has
  // allowed them, which it asks only from their own click (askToNotify).
  async notify(title, body, onClick) {
    if (this.notifyPermission() !== "granted") return;
    const n = new Notification(title, { body });
    n.onclick = () => { window.focus(); n.close(); onClick?.(); };
  },
  notifyPermission() { return "Notification" in window ? Notification.permission : "unsupported"; },
  async askToNotify() { return "Notification" in window ? Notification.requestPermission() : "unsupported"; },
  async speak(text) {
    if (!("speechSynthesis" in window)) throw new Error("This browser cannot read aloud.");
    await this.stopSpeaking();
    await new Promise((resolve, reject) => {
      this._speakingDone = resolve;
      const utterance = new SpeechSynthesisUtterance(text);
      utterance.onend = resolve;
      utterance.onerror = e => ["canceled", "interrupted"].includes(e.error) ? resolve() : reject(new Error(`Read aloud: ${e.error}`));
      speechSynthesis.speak(utterance);
    });
  },
  async stopSpeaking() { if ("speechSynthesis" in window) speechSynthesis.cancel(); this._speakingDone?.(); this._speakingDone = null; },
  async voice(text) {
    const stop = new AbortController();
    const r = await fetch("/v1/speak", { method: "POST", credentials: "same-origin", signal: stop.signal, headers: { "x-magnus-client": "web", "content-type": "application/json" }, body: JSON.stringify({ text }) });
    if (!r.ok) { const t = await r.text(); let body = t; try { body = JSON.parse(t); } catch { /* plain text */ } throw errorOf(r.status, body); }
    const rate = Number(/rate=(\d+)/.exec(r.headers.get("content-type") || "")?.[1]);
    if (!rate || !r.body) { stop.abort(); throw new Error("The server's voice did not say its rate."); }
    const sound = new SoundStream(() => stop.abort());
    sound.rate = rate;
    const reader = r.body.getReader();
    (async () => {
      try { for (;;) { const { done, value } = await reader.read(); if (done) break; sound.push(value); } sound.end(); }
      catch (e) { sound.end(stop.signal.aborted ? null : String(/** @type {any} */ (e)?.message || e)); }
    })();
    return sound;
  },
  async download(path, name) {
    const a = document.createElement("a");
    a.href = path; a.download = name; document.body.append(a); a.click(); a.remove();
    return name;
  },
  async openExternal(url) { window.open(url, "_blank", "noopener"); },
  // The server serves this page, so it is always the server's own version.
  async updateState() { return null; },
  async updateLook() { return null; },
  pageWorks() {},
  async whatsNew() { return null; },
  onUpdateReady() {},
  // A browser draws the page itself: there is no window to color.
  async setBackground() {},
  async systemLook() { return {}; },
  async sandboxUrl(html) { return (await this.api("POST", "/v1/ui/frames", { html })).url; },
  // A connector's view, served by the server under the policy it keeps with it.
  async viewFrameUrl(id) {
    const f = await this.api("POST", `/v1/ui/apps/${encodeURIComponent(id)}/frame`, {});
    return { url: f.url, ownOrigin: !!f.own_origin };
  },
  async putBytes(path, bytes) {
    const r = await fetch(path, { method: "PUT", credentials: "same-origin", body: bytes });
    if (!r.ok) throw errorOf(r.status, await r.text());
  },
  // Connecting this computer needs the desktop app.
  async localState() { return null; },
  async loginStart() { return null; },
  async setLoginStart() {},
  async pickFolder() {
    if (typeof window !== "undefined" && typeof window.showDirectoryPicker === "function") {
      try { const dir = await window.showDirectoryPicker(); return dir?.name || null; } catch { return null; }
    }
    return null;
  },
  // A program on this computer is used through the desktop app.
  async desktopDevice() { return null; },
  async desktopRefresh() {},
  displayOpen(computer, ticket, prefix, onBytes, onEnd) {
    const scheme = location.protocol === "https:" ? "wss:" : "ws:";
    // A server that knows the deflated screen chooses it; an older one sends it raw.
    const offered = [prefix + ticket, ...(Rfb.canInflate() ? [Rfb.DEFLATE] : []), "magnus.display"];
    const socket = new WebSocket(`${scheme}//${location.host}/v1/computers/${encodeURIComponent(computer)}/display`, offered);
    socket.binaryType = "arraybuffer";
    let push = null;
    socket.onopen = () => { if (socket.protocol === Rfb.DEFLATE) push = Rfb.inflater(onBytes, reason => { socket.onclose = null; socket.close(); onEnd(reason); }); };
    socket.onmessage = e => (push || onBytes)(new Uint8Array(e.data));
    socket.onclose = () => onEnd();
    return { send: bytes => { if (socket.readyState === WebSocket.OPEN) socket.send(bytes); }, close: () => { socket.onclose = null; socket.close(); } };
  },
  events(onInvalidation, onState) {
    if (typeof EventSource === "undefined") return null;
    const es = new EventSource("/v1/events", { withCredentials: true });
    es.onopen = () => onState?.(true);
    es.onmessage = e => {
      try {
        const msg = JSON.parse(e.data);
        if (msg && Array.isArray(msg.domains) && msg.domains.length) onInvalidation?.(msg);
      } catch { /* ignore non-JSON frames */ }
    };
    es.onerror = () => onState?.(false);
    return { close: () => { es.onopen = es.onmessage = es.onerror = null; es.close(); onState?.(false); } };
  },
  async dataUrl(path) {
    const r = await fetch(path, { credentials: "same-origin" });
    if (!r.ok) throw errorOf(r.status, await r.text());
    const blob = await r.blob();
    return new Promise((ok, no) => { const f = new FileReader(); f.onload = () => ok(f.result); f.onerror = no; f.readAsDataURL(blob); });
  },
};

window.Magnus = appBridge || webBridge;
window.ApiError = ApiError;
