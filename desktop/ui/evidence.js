// A task's evidence (spec rev 147, Evidence comes from the record): what the
// server's own log proves was done (receipts), what it read back after each
// irreversible action, the sources each claim links to, and what was not
// done. None of it rests on the agent's word; the server attaches it.
"use strict";

/** @typedef {{ call_id: string, tool: string, read?: string|null, found?: any, matches?: boolean|null, note: string }} ReadBack */
/** @typedef {{ call_id: string, tool: string, what: string, to: string[], at: string, read_back?: ReadBack|null }} Receipt */
/** @typedef {{ call_id: string, tool: string, status: string, what: string }} NotDone */
/** @typedef {{ claim: string, call_id: string, tool?: string|null, at?: string|null }} Source */
/** @typedef {{ receipts: Receipt[], not_done: NotDone[], sources: Source[], status_line?: string|null }} Evidence */

const NOT_DONE_SAID = { denied: "Not allowed", failed: "Didn't work", unknown: "Not sure it happened", read_back_differs: "Checked afterwards: not done" };

/** Format concise scalar fields from a read-back payload for inline display. @param {any} found */
function readBackSummary(found) {
  if (!found || typeof found !== "object" || Array.isArray(found)) return "";
  const pairs = Object.entries(found)
    .filter(([, v]) => v !== null && v !== undefined && v !== "" && typeof v !== "object")
    .slice(0, 3)
    .map(([k, v]) => `${k.replace(/_/g, " ")}: ${String(v).slice(0, 80)}`);
  return pairs.length ? `<div class="small muted" data-read-back-summary>${esc(pairs.join(" · "))}</div>` : "";
}

// What the server read back, in one line, with key verified fields shown and full record a tap away.
/** @param {ReadBack|null|undefined} rb */
function readBackLine(rb) {
  if (!rb) return "";
  const cls = rb.matches === true ? "ok" : rb.matches === false ? "warn" : "";
  const said = rb.matches === true ? "Checked afterwards: done" : rb.matches === false ? "Checked afterwards: not done" : "Not checked afterwards";
  const summary = readBackSummary(rb.found);
  const found = rb.found && Object.keys(rb.found).length ? `<details class="small"><summary>What the check found</summary><pre>${esc(JSON.stringify(rb.found, null, 2))}</pre></details>` : "";
  const why = readBackWhy(rb);
  return `<div class="small" data-read-back="${esc(rb.matches === true ? "matches" : rb.matches === false ? "differs" : "none")}"><span class="chip ${cls}">${esc(said)}</span>${why ? ` <span class="muted">${esc(why)}</span>` : ""}${summary}${found}</div>`;
}

// Why a check came out as it did, in plain words. The server's note is
// written for the model and names tools, so it is not shown.
/** @param {ReadBack} rb */
function readBackWhy(rb) {
  if (rb.matches === true) return "";
  if (rb.matches === false) return "What the app shows is not what was done.";
  if (!rb.read) return "This app has no way set up to check it.";
  return /was held/.test(rb.note || "") ? "The check was held." : "The check could not run.";
}

/** @param {Receipt} r */
function receiptRow(r) {
  const undo = r.reversible ? ` · <button type="button" class="link small" data-receipt-undo="${esc(r.call_id)}" data-receipt-what="${esc(r.what)}" data-receipt-tool="${esc(r.tool)}">Undo</button>` : "";
  const to = Array.isArray(r.to) && r.to.length ? `<div class="small muted receipt-to" data-receipt-to>To: ${r.to.map(esc).join(", ")}</div>` : "";
  return `<li data-receipt="${esc(r.call_id)}"><div>${esc(r.what)}</div>${to}<div class="small faint">${esc(when(r.at))}${undo}</div>${readBackLine(r.read_back)}</li>`;
}

/** Format receipts as a shareable verifiable Markdown proof block.
 * @param {string} title @param {Receipt[]} receipts */
function receiptsToMarkdown(title, receipts) {
  const lines = [`## What Magnus did — ${title || "Task"}`, ""];
  for (const r of receipts || []) {
    const rb = r.read_back?.matches === true ? "✓ Checked afterwards" : r.read_back?.matches === false ? "⚠ Checked afterwards: not done" : "Recorded";
    const to = Array.isArray(r.to) && r.to.length ? ` (To: ${r.to.join(", ")})` : "";
    lines.push(`- **${r.what}**${to} — ${r.at || ""} · ${rb}`);
  }
  return lines.join("\n");
}

/** Format receipts as structured JSON for audit attachment.
 * @param {string} title @param {Receipt[]} receipts */
function receiptsToJson(title, receipts) {
  return JSON.stringify({ title: title || "Task", exported_at: new Date().toISOString(), receipts: receipts || [] }, null, 2);
}

/** @type {Record<string, { title: string, receipts: Receipt[] }>} */
const EvidenceCache = {};

if (typeof document !== "undefined" && typeof document.addEventListener === "function") {
  document.addEventListener("click", async e => {
    const copyBtn = e.target.closest?.("[data-evidence-copy-md]");
    if (copyBtn) {
      e.preventDefault();
      const entry = EvidenceCache[copyBtn.dataset.evidenceCopyMd];
      if (!entry) return;
      const md = receiptsToMarkdown(entry.title, entry.receipts);
      try { await navigator.clipboard?.writeText?.(md); if (typeof toast === "function") toast("Copied what Magnus did."); }
      catch { if (typeof toast === "function") toast("Copy failed."); }
      return;
    }
    const dlBtn = e.target.closest?.("[data-evidence-download-json]");
    if (dlBtn) {
      e.preventDefault();
      const entry = EvidenceCache[dlBtn.dataset.evidenceDownloadJson];
      if (!entry) return;
      const blob = new Blob([receiptsToJson(entry.title, entry.receipts)], { type: "application/json" });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = `magnus-receipts-${dlBtn.dataset.evidenceDownloadJson}.json`;
      document.body.append(a);
      a.click();
      setTimeout(() => { URL.revokeObjectURL(a.href); a.remove(); }, 1000);
      return;
    }
    const b = e.target.closest?.("[data-receipt-undo]");
    if (!b || typeof Server === "undefined") return;
    e.preventDefault();
    const callId = b.dataset.receiptUndo, what = b.dataset.receiptWhat || b.dataset.receiptTool || "that action";
    // On a task's page, the task undoes it; under a chat answer, the chat is asked.
    const taskId = b.closest("[data-task-page]")?.dataset.taskPage || null;
    const thread = !taskId && typeof App !== "undefined" ? App.thread : null;
    b.disabled = true;
    try {
      if (taskId && Server.tasks?.undo) {
        const u = await Server.tasks.undo(taskId, callId);
        if (typeof toast === "function") toast("Undo started.");
        if (u?.task_id && typeof location !== "undefined") location.hash = `#/task/${encodeURIComponent(u.task_id)}`;
      } else {
        const r = await Server.chat.send({ text: `Undo this action (${callId}): ${what}`, ...(thread ? { thread } : {}) });
        if (typeof toast === "function") toast("Started an undo request.");
        if (r?.thread && typeof location !== "undefined") location.hash = `#/chat/${encodeURIComponent(r.thread)}`;
      }
    } catch (err) {
      b.disabled = false;
      if (typeof toast === "function") toast(err.message);
    }
  });
}

// A running task's status line changes with every step it takes. Drawn into
// the card's HTML, each step changed the conversation's HTML and the whole
// thread was redrawn on every poll (0.2.6-test.109: the chat window kept
// refreshing). The card holds a fixed slot; the line is set in place.
/** @type {Record<string, string>} */
const StatusLines = {};
/** @param {{ task_id: string, status_line?: string|null }} t @param {string} cls */
function statusLineSlot(t, cls) {
  StatusLines[t.task_id] = t.status_line || "Working on it";
  return `<span class="${cls}" data-status-line="${esc(t.task_id)}">Working on it</span>`;
}
/** @param {ParentNode|null|undefined} root */
function liveStatusLines(root) {
  for (const el of root?.querySelectorAll?.("[data-status-line]") || []) {
    const line = StatusLines[el.dataset.statusLine];
    if (line && el.textContent !== line) el.textContent = line;
  }
}

// The result's evidence, after the deliverable: receipts with their
// read-backs, sources, and anything not done.
/** @param {{ task_id?: string, title?: string, evidence?: Evidence }} t */
function evidenceSection(t) {
  const e = t.evidence;
  if (!e) return "";
  const parts = [];
  if (e.receipts?.length) {
    const key = t.task_id || "task";
    EvidenceCache[key] = { title: t.title || "Task", receipts: e.receipts };
    parts.push(`<div class="spread" style="align-items:center;gap:8px;flex-wrap:wrap"><h3>What was done</h3><div class="row" style="gap:6px"><button type="button" class="small" data-evidence-copy-md="${esc(key)}">Copy</button><button type="button" class="small" data-evidence-download-json="${esc(key)}">Download the record</button></div></div><ul class="receipts" data-receipts>${e.receipts.map(receiptRow).join("")}</ul>`);
  }
  if (e.sources?.length) {
    parts.push(`<h3>Where this came from</h3><ul class="sources" data-sources>${e.sources.map(s => {
      return `<li><span>${esc(s.claim)}</span>${s.at ? ` <span class="small faint">${esc(when(s.at))}</span>` : ""}</li>`;
    }).join("")}</ul>`);
  }
  if (e.not_done?.length) {
    parts.push(`<h3>Not done</h3><ul class="not-done" data-not-done>${e.not_done.map(n => `<li><span class="chip warn">${esc(NOT_DONE_SAID[n.status] || n.status)}</span> ${esc(n.what)}</li>`).join("")}</ul>`);
  }
  return parts.join("");
}

// An answer's steps (`evidence::steps` on the server): each action Magnus
// took, in plain words, with how it went. While a turn is running, it shows
// an Antigravity-style live work strip (current action + step count + chevron
// dropdown with grouped operations). Once finished, it collapses into a single
// scannable line linking to the right-side task panel and the human-readable
// task page.
const STEP_SAID = { done: "Done", failed: "Didn't work", running: "Working on it", stopped: "Stopped" };
const STEP_MARK = { done: "✓", failed: "✗", running: "…", stopped: "–" };
/** @typedef {{ doing: string, state: string, at?: string }} Step */
/** @typedef {{ doing: string, state: string, items: Step[] }} StepGroup */

/** Group consecutive identical operations so repetitive reads don't flood the list.
 * @param {Step[]} steps @returns {StepGroup[]} */
function groupSteps(steps) {
  /** @type {StepGroup[]} */
  const groups = [];
  for (const s of steps || []) {
    const prev = groups[groups.length - 1];
    if (prev && prev.doing === s.doing) {
      prev.items.push(s);
      if (s.state === "running") prev.state = "running";
      else if (s.state === "failed" && prev.state !== "running") prev.state = "failed";
      else if (s.state === "stopped" && prev.state === "done") prev.state = "stopped";
    } else {
      groups.push({ doing: s.doing, state: s.state, items: [s] });
    }
  }
  return groups;
}

/** Short plain-English headline for a list of steps (up to 2 distinct actions).
 * @param {Step[]} steps */
function summarizeSteps(steps) {
  if (!steps?.length) return "";
  const seen = [];
  for (const s of steps) {
    if (s.doing && !seen.includes(s.doing)) seen.push(s.doing);
    if (seen.length === 2) break;
  }
  const base = seen.join(", ");
  return seen.length < new Set(steps.map(s => s.doing)).size ? `${base}, and more` : base;
}

/** Render grouped steps; groups with >1 call expand inline to show each operation.
 * @param {Step[]} steps */
function stepItems(steps) {
  return groupSteps(steps).map(g => {
    const mark = `<span class="step-mark" title="${esc(STEP_SAID[g.state] || g.state)}">${STEP_MARK[g.state] || "·"}</span>`;
    if (g.items.length === 1) {
      return `<li data-step-state="${esc(g.state)}">${mark}<span>${esc(g.doing)}</span></li>`;
    }
    const failed = g.items.filter(i => i.state === "failed").length;
    const sub = g.items.map((i, idx) => `<li data-step-state="${esc(i.state)}"><span class="step-mark" title="${esc(STEP_SAID[i.state] || i.state)}">${STEP_MARK[i.state] || "·"}</span><span>${esc(i.doing)} #${idx + 1}${i.at && typeof when === "function" ? ` <span class="small faint">${esc(when(i.at))}</span>` : ""}</span></li>`).join("");
    return `<li data-step-state="${esc(g.state)}"><details class="step-group"><summary>${mark}<span>${esc(g.doing)}</span><span class="step-count">${g.items.length}${failed ? ` · ${failed} failed` : ""}</span><span class="work-chevron" aria-hidden="true"></span></summary><ol class="step-sublist">${sub}</ol></details></li>`;
  }).join("");
}

/** A finished answer's compact task line: links directly to the right-side
 * task panel and the full human-readable task page.
 * @param {{ id: string, task_id?: string, steps?: Step[], evidence?: Evidence }} e */
function answerWork(e) {
  const steps = e.steps || [];
  const receipts = e.evidence?.receipts || [];
  const notDone = e.evidence?.not_done || [];
  if (!steps.length && !receipts.length && !notDone.length) return "";
  const failed = steps.filter(s => s.state === "failed").length + notDone.length;
  const verified = receipts.some(r => r.read_back?.matches === true);
  const state = failed ? "failed" : "done";
  const mark = failed ? "✗" : "✓";
  const summary = summarizeSteps(steps) || (receipts[0]?.what) || "Completed task";
  const count = steps.length ? `${steps.length} ${steps.length === 1 ? "step" : "steps"}` : "";
  const bits = [count, failed ? `${failed} didn't work` : "", verified ? "Checked" : ""].filter(Boolean).join(" · ");
  const taskId = e.task_id || "";
  const panelLink = taskId
    ? `<a class="answer-work-main" href="#/task/${enc(taskId)}" data-open="task:${esc(taskId)}"><span class="step-mark">${mark}</span><span class="answer-work-summary">${esc(summary)}</span>${bits ? `<span class="answer-work-meta">${esc(bits)}</span>` : ""}</a>`
    : `<span class="answer-work-main"><span class="step-mark">${mark}</span><span class="answer-work-summary">${esc(summary)}</span>${bits ? `<span class="answer-work-meta">${esc(bits)}</span>` : ""}</span>`;
  const pageLink = taskId
    ? `<a class="answer-work-page" href="#/task/${enc(taskId)}">Full steps →</a>`
    : "";
  return `<div class="answer-work-line" data-work-state="${state}" data-key="work:${esc(e.id)}">${panelLink}${pageLink}</div>`;
}

/** Render a running task's plan checklist (Claude-style: done ✓, active spinner, upcoming ○).
 * @param {string} id */
function livePlanItems(id) {
  const t = typeof App !== "undefined" ? (App.tasks || []).find(x => x.task_id === id) : null;
  const units = t?.plan?.units || [];
  if (!units.length) return "";
  return units.map(u => {
    const st = u.status || "pending";
    const ic = st === "done" ? `<span class="live-plan-ic" aria-hidden="true">✓</span>`
      : st === "active" ? `<span class="live-plan-ic" aria-hidden="true"><span class="live-plan-spin"></span></span>`
      : `<span class="live-plan-ic" aria-hidden="true">◌</span>`;
    return `<li data-plan-state="${esc(st)}">${ic}<span>${esc(u.goal || "")}</span></li>`;
  }).join("");
}

/** @type {Record<string, { steps: Step[], status?: string, waiting?: string }>} */
const LiveSteps = {};
/** A working turn's live strip: optional calm plan checklist + single borderless
 * plain-English line + chevron dropdown. Shown only while the turn is active.
 * @param {string} id @param {Step[]|undefined} steps @param {string} [status] @param {string} [waiting] */
function liveStepsSlot(id, steps, status = "running", waiting = "") {
  LiveSteps[id] = { steps: steps || [], status, waiting };
  const label = liveWorkHeadline(steps || [], status, waiting);
  const n = (steps || []).length;
  const count = n ? `${n} ${n === 1 ? "step" : "steps"}` : "";
  return `<ol class="live-plan" data-plan-live="${esc(id)}">${livePlanItems(id)}</ol><details class="live-work" data-live-work="${esc(id)}" data-live-state="${esc(status)}"><summary><span class="live-work-dot" aria-hidden="true"></span><span class="live-work-label" data-live-label="${esc(id)}">${esc(label)}</span><span class="live-work-count" data-live-count="${esc(id)}">${esc(count)}</span><span class="work-chevron" aria-hidden="true"></span></summary><ol class="step-list" data-steps-live="${esc(id)}"></ol></details>`;
}

/** @param {Step[]} steps @param {string} status @param {string} waiting */
function liveWorkHeadline(steps, status, waiting) {
  if (status !== "running") return waiting || "Paused";
  const active = [...steps].reverse().find(s => s.state === "running") || steps[steps.length - 1];
  return active?.doing || "Working on it…";
}

/** @param {ParentNode|null|undefined} root */
function liveSteps(root) {
  for (const el of root?.querySelectorAll?.("[data-plan-live]") || []) {
    const html = livePlanItems(el.dataset.planLive);
    if (el._html !== html) { el.innerHTML = html; el._html = html; }
  }
  for (const el of root?.querySelectorAll?.("[data-steps-live]") || []) {
    const id = el.dataset.stepsLive;
    const entry = LiveSteps[id] || { steps: [], status: "running", waiting: "" };
    const steps = entry.steps || [];
    const html = stepItems(steps);
    if (el._html !== html) { el.innerHTML = html; el._html = html; }
    const box = el.closest("[data-live-work]");
    if (box) {
      const lbl = box.querySelector("[data-live-label]");
      const cnt = box.querySelector("[data-live-count]");
      const nextLabel = liveWorkHeadline(steps, entry.status || "running", entry.waiting || "");
      const nextCount = steps.length ? `${steps.length} ${steps.length === 1 ? "step" : "steps"}` : "";
      if (lbl && lbl.textContent !== nextLabel) lbl.textContent = nextLabel;
      if (cnt && cnt.textContent !== nextCount) cnt.textContent = nextCount;
    }
  }
}
