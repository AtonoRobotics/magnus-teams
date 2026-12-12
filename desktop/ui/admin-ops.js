// Admin › Operations (spec rev 141): updates (channel, install, roll back),
// the server's own channel beside the desktop apps',
// backups and their restore checks, computers and capacity, and health.
// Every backup is restored in memory as soon as it is written, and the
// result of that check is shown with it.
"use strict";

/**
 * @typedef {{version: string, automatic: boolean, latest: ?{version: string, notes: ?string}, available: boolean, updating: ?{from: string, to: string, rollback: boolean}, last: ?{what: string, to: string, detail: string, at: string}, previous: ?string, desktop: {channels: Array<{channel: string, published: ?string, who: string}>, everyone: string}, server?: {channel: string, channels: Array<{channel: string, published: ?string}>}}} AdminUpdates
 * @typedef {{every_hours: number, keep_days: number, copy_to: ?string, latest: ?{file: string, restored: boolean, detail: string, at: string}, copy: ?{copied: boolean, detail: string, at: string}, files: Array<{file: string, bytes: number}>, scrub_pending: ?{files: string[], detail: string}}} AdminBackups
 * @typedef {{checked: boolean, behind: boolean, version?: ?string, expected: string, message?: string, command?: string}} AdminComputerService
 * @typedef {{computers: Array<{id: string, person: ?string, workspace: ?string, status: string, controller: ?string}>, capacity: {set_up: boolean, answers?: boolean, live?: number, max_live?: number, computers?: number, max_computers?: number, error?: string, service?: AdminComputerService}}} AdminComputers
 * @typedef {{services: Array<{name: string, up: boolean, note?: ?string}>, host: {cpus: number, load: ?number, memory_used: ?number, disk_used: ?number}}} AdminHealth
 * @typedef {{version: string, ready: boolean, pass: number, warn: number, fail: number, checks: Array<{id: string, area: string, severity: "pass"|"warn"|"fail", summary: string, remediation?: ?string}>}} AdminDoctor
 */

/** How often to poll for the server coming back after an update starts. */
const OPS_UPDATE_POLL_MS = 2000;
/** How long to keep showing pending update progress while waiting for restart. */
const OPS_UPDATE_WAIT_MS = 180000;

/** @type {?{kind: "install"|"rollback", from: string, to: string, startedAt: number}} */
let opsPending = null;
/** @type {ReturnType<typeof setInterval>|null} */
let opsPollTimer = null;
let opsInFlight = false;

/** Stop polling for a server restart after an update. */
function opsStopWatch() {
  if (opsPollTimer) { clearInterval(opsPollTimer); opsPollTimer = null; }
}

/** Active pending update state for `u`, clearing stale entries once the server version changes or fails.
 * @param {AdminUpdates} u */
function opsActiveUpdate(u) {
  if (u.updating) return u.updating;
  if (!opsPending) return null;
  if (u.version !== opsPending.from || Date.now() - opsPending.startedAt > OPS_UPDATE_WAIT_MS) {
    opsPending = null;
    opsStopWatch();
    return null;
  }
  return { from: opsPending.from, to: opsPending.to, rollback: opsPending.kind === "rollback" };
}

/** A fraction as a whole percentage. @param {?number} f */
const opsPercent = f => typeof f === "number" ? `${Math.round(f * 100)}%` : "–";

/** @param {AdminUpdates} u */
function opsUpdates(u) {
  const active = opsActiveUpdate(u);
  const busy = !!active;
  const last = u.last ? `<p class="small${u.last.what === "failed" ? " bad" : " muted"}">Last: ${esc(u.last.what)} ${esc(u.last.to)} ${esc(when(u.last.at))}${u.last.detail ? `: ${esc(u.last.detail)}` : ""}</p>` : "";
  return `<section class="card" data-ops-updates><h3>Updates</h3>
    <p>Magnus ${esc(u.version)}${active ? ` <span class="chip">${active.rollback ? "Rolling back" : "Updating"} to ${esc(active.to || "new release")}…</span>` : ""}</p>
    ${u.available ? `<p>${esc(u.latest?.version)} is available.</p><button class="primary" data-ops-install${busy ? " disabled" : ""}>${busy && !active.rollback ? `Installing ${esc(u.latest?.version)}…` : `Install ${esc(u.latest?.version)}`}</button>` : `<p class="small muted">Up to date${u.automatic ? "; updates install on their own" : ""}.</p>`}
    ${u.previous ? `<button data-ops-rollback${busy ? " disabled" : ""}>${busy && active.rollback ? `Rolling back to ${esc(u.previous)}…` : `Roll back to ${esc(u.previous)}`}</button>` : ""}
    ${last}
    ${u.server ? `<label class="small">This server updates from <select data-ops-server-channel aria-label="Server channel">${u.server.channels.map(c => `<option value="${esc(c.channel)}"${c.channel === u.server?.channel ? " selected" : ""}>${esc(c.channel)}${c.published ? ` (${esc(c.published)})` : ""}</option>`).join("")}</select></label>` : ""}
    <label class="small">Desktop apps of everyone else follow <select data-ops-channel aria-label="Desktop channel">${(u.desktop?.channels || []).map(c => `<option value="${esc(c.channel)}"${c.channel === u.desktop.everyone ? " selected" : ""}>${esc(c.channel)}${c.published ? ` (${esc(c.published)})` : ""}</option>`).join("")}</select></label>
  </section>`;
}

/** @param {AdminBackups} b */
function opsBackups(b) {
  const l = b.latest;
  return `<section class="card" data-ops-backups><h3>Backups</h3>
    <p class="small muted">Every ${esc(b.every_hours)} hours, each kept ${esc(b.keep_days)} days${b.copy_to ? `, copied to ${esc(b.copy_to)}` : ", on this server's disk only"}.</p>
    ${l ? `<p data-ops-restore-check class="${l.restored ? "" : "bad"}">${l.restored ? "The latest backup restored in its check" : "The latest backup did not restore"} (${esc(when(l.at))})${l.restored ? "." : `: ${esc(l.detail)}`}</p>` : `<p class="small muted" data-ops-restore-check>No backup yet.</p>`}
    ${b.copy && !b.copy.copied ? `<p class="small bad">The copy off the server failed: ${esc(b.copy.detail)}</p>` : ""}
    ${b.scrub_pending ? `<p class="small bad">${b.scrub_pending.files.length} backups still hold deleted content: ${esc(b.scrub_pending.detail)}</p>` : ""}
    <p class="small">${b.files.length} backup${b.files.length === 1 ? "" : "s"} kept.</p>
    <button data-ops-backup>Back up now</button></section>`;
}

/** @param {AdminComputers} c */
function opsComputers(c) {
  const cap = c.capacity;
  const head = !cap.set_up ? "No computers are set up on this server." : !cap.answers ? `The computer service is not answering: ${esc(cap.error || "")}` : `${cap.live} of ${cap.max_live} running; ${cap.computers} of ${cap.max_computers} exist.`;
  const svc = cap.service;
  // Root installs the computer service; the server cannot update it by itself.
  const behind = svc?.behind ? `<div data-ops-computerd-behind><p class="small bad">${esc(svc.message || "")} It runs ${esc(svc.version || "a release from before it could say")}; this server is ${esc(svc.expected)}. On the server, run:</p>
    <pre class="small mono">${esc(svc.command || "")}</pre></div>` : "";
  return `<section class="card" data-ops-computers><h3>Computers and capacity</h3><p class="small">${head}</p>${behind}
    ${c.computers.length ? `<table class="t"><tbody>${c.computers.map(x => `<tr><td class="small mono">${esc(x.id)}</td><td class="small">${esc(x.person || x.workspace || "")}</td><td class="small">${esc(x.status)}${x.controller ? `, ${esc(x.controller)} has the screen` : ""}</td></tr>`).join("")}</tbody></table>` : ""}</section>`;
}

/** @param {AdminHealth} h */
function opsHealth(h) {
  return `<section class="card" data-ops-health><h3>Health</h3>
    <ul class="small">${h.services.map(s => `<li><span class="chip${s.up ? "" : " bad"}">${s.up ? "Up" : "Down"}</span> ${esc(s.name)}${s.note ? ` <span class="muted">${esc(s.note)}</span>` : ""}</li>`).join("")}</ul>
    <p class="small muted">${esc(h.host.cpus)} CPUs, load ${esc(h.host.load ?? "–")} · memory ${opsPercent(h.host.memory_used)} used · disk ${opsPercent(h.host.disk_used)} used</p></section>`;
}

/** @param {AdminDoctor} d */
function opsDoctor(d) {
  const status = d.ready ? `<span class="chip">Ready</span>` : `<span class="chip bad">Action needed</span>`;
  return `<section class="card" data-ops-doctor><h3>Production readiness</h3>
    <p class="small">${status} ${esc(String(d.pass ?? 0))} pass · ${esc(String(d.warn ?? 0))} warn · ${esc(String(d.fail ?? 0))} fail</p>
    <ul class="small">${(d.checks || []).map(c => {
      const sev = c.severity === "fail" ? "FAIL" : c.severity === "warn" ? "WARN" : "PASS";
      const cls = c.severity === "pass" ? "chip" : "chip bad";
      const fix = c.remediation ? ` <span class="muted">${esc(c.remediation)}</span>` : "";
      return `<li><span class="${cls}">${sev}</span> <span class="muted">${esc(c.area)}</span> ${esc(c.summary)}${fix}</li>`;
    }).join("")}</ul></section>`;
}

/** Poll until the server restarts onto the new version, then check for the matching desktop update.
 * @param {HTMLElement} el @param {string} fromVersion @param {() => Promise<void>} again */
function opsWatchRestart(el, fromVersion, again) {
  if (el.isConnected !== true) return;
  opsStopWatch();
  const startedAt = Date.now();
  opsPollTimer = setInterval(async () => {
    if (!opsPending || Date.now() - startedAt > OPS_UPDATE_WAIT_MS) { opsStopWatch(); return; }
    if (document.hidden) return;
    try {
      const v = await Server.version({ background: true });
      if (v?.version && v.version !== fromVersion) {
        opsPending = null;
        opsStopWatch();
        if (typeof App !== "undefined") App.serverVersion = v.version;
        if (typeof refreshUpdate === "function") refreshUpdate(true);
        if (el.isConnected) again().catch(() => {});
      }
    } catch { /* server is restarting */ }
  }, OPS_UPDATE_POLL_MS);
}

registerAdminSection("operations", async el => {
  const [u, b, c, h, d] = await Promise.all([
    Server.admin.updates(), Server.admin.backups(), Server.admin.computers(), Server.admin.health(),
    Server.admin.doctor().catch(() => null),
  ]);
  if (typeof App !== "undefined" && u?.version) App.serverVersion = u.version;
  paint(el, `<h2>Operations</h2><div class="admin-cards">${opsUpdates(u)}${opsBackups(b)}${opsComputers(c)}${opsHealth(h)}${d ? opsDoctor(d) : ""}</div>`);
  const again = () => AdminState.sections.get("operations")?.(el);
  /** @param {any} err */
  const failed = err => { if (!err.cancelled) toast(err.body?.error || err.message); };
  el.onclick = async e => {
    const t = /** @type {HTMLElement} */ (e.target);
    if (opsInFlight || t.hasAttribute?.("disabled")) return;
    const isInstall = t.matches("[data-ops-install]");
    const isRollback = t.matches("[data-ops-rollback]");
    const isBackup = t.matches("[data-ops-backup]");
    if (!isInstall && !isRollback && !isBackup) return;
    if ((isInstall || isRollback) && opsActiveUpdate(u)) return;
    opsInFlight = true;
    t.setAttribute?.("disabled", "");
    try {
      if (isInstall) {
        if (!await ask("Install the update now? Magnus restarts, and running tasks continue after.", "Install")) { t.removeAttribute?.("disabled"); return; }
        const res = await Server.admin.install();
        if (res?.status !== "up_to_date") {
          opsPending = { kind: "install", from: u.version, to: u.latest?.version || res?.latest || "", startedAt: Date.now() };
          opsWatchRestart(el, u.version, again);
        }
        toast("Installing update. Magnus will restart when ready.");
      } else if (isRollback) {
        if (!await ask("Go back to the release kept? Magnus restarts.", "Roll back", true)) { t.removeAttribute?.("disabled"); return; }
        await Server.admin.rollback();
        opsPending = { kind: "rollback", from: u.version, to: u.previous || "", startedAt: Date.now() };
        opsWatchRestart(el, u.version, again);
        toast("Rolling back. Magnus will restart when ready.");
      } else if (isBackup) {
        await Server.admin.backUp();
        toast("Backed up.");
      }
    } catch (err) {
      opsPending = null;
      opsStopWatch();
      t.removeAttribute?.("disabled");
      failed(err);
    } finally {
      opsInFlight = false;
    }
    try { await again(); } catch { /* server may already be restarting */ }
  };
  el.onchange = async e => {
    const s = /** @type {HTMLSelectElement} */ (e.target);
    const which = s.matches("[data-ops-server-channel]") ? "server" : s.matches("[data-ops-channel]") ? "desktop" : null;
    if (!which) return;
    try { await Server.admin.setUpdateChannel(which, s.value); toast("Saved."); }
    catch (err) { failed(err); }
    await again();
  };
});
