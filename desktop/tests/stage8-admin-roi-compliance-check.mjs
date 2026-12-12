// Checks Admin ROI overview card, Security SIEM NDJSON + signed compliance
// bundle exports, and Operations preflight doctor readiness card.
import assert from "node:assert/strict";
import { load, draw, node } from "./admin-harness.mjs";

// 1. Admin > Overview renders the ROI & autonomy card safely.
{
  const ctx = load("admin-overview.js", {
    "GET /v1/admin/overview": {
      version: "0.2.5",
      running: { tasks: 2, waiting: 1, signed_in: 3, computers: 1 },
      computers: { set_up: true, answers: true, live: 1, max_live: 4, computers: 2, max_computers: 8 },
      people: { total: 5, invited: 1 },
      kill_switch: false,
      recent_errors: [],
      alerts: [],
    },
    "GET /v1/admin/kill-switch": { engaged: false },
    "GET /v1/admin/roi": {
      month: "2026-12",
      completed_tasks: 14,
      workflow_zero_llm_pct: 80,
      autonomy_rate_pct: 92,
      estimated_hours_saved: 4.5,
      estimated_value_usd: 292.5,
      cost_per_completed_task_usd: 0.14,
    },
  });
  await draw(ctx, "overview");
  const roiBox = ctx.els.get('[data-overview-card="roi"]');
  assert.ok(roiBox, "overview rendered ROI card slot");
  assert.match(roiBox.html, /ROI &amp; autonomy \(2026-12\)/);
  assert.match(roiBox.html, /<strong>14<\/strong> completed tasks · 4\.5 hrs saved \(\$293\)/);
  assert.match(roiBox.html, /92% auto-handled · 80% zero-LLM workflow steps · \$0\.14\/task/);

  const xss = load("admin-overview.js", {
    "GET /v1/admin/overview": { version: "0.2.5", running: {}, computers: { set_up: false }, people: { total: 0, invited: 0 }, alerts: [] },
    "GET /v1/admin/kill-switch": { engaged: false },
    "GET /v1/admin/roi": { month: "<img src=x onerror=alert(1)>" },
  });
  await draw(xss, "overview");
  const xssHtml = xss.els.get('[data-overview-card="roi"]').html;
  assert.ok(!xssHtml.includes("<img"), "month text in ROI card must be HTML-escaped");
  assert.match(xssHtml, /&#60;img src=x onerror=alert\(1\)&#62;/);
}

// 2. Admin > Security exports SIEM NDJSON and signed compliance bundles with filter preserved.
{
  const downloads = [];
  const ctx = load("admin-security.js", {
    "GET /v1/admin/sign-in-policy": { code_required: true, lockout_enabled: true, lockout_permanent: false, idle_minutes: 30, max_hours: 12, lockout_failures: 5, lockout_wait_minutes: 15, lockout_max_wait_minutes: 60 },
    "GET /v1/admin/audit": { entries: [] },
    "GET /v1/admin/retention": { trash_days: 30, backup_days: 14 },
    "GET /v1/admin/developer-access": { sessions: [] },
    "GET /v1/admin/audit/ndjson?actor=ada&action=rule": {
      filename: "magnus-audit.ndjson",
      count: 1,
      head_hash: "abc123",
      ndjson: '{"seq":1,"action":"rule"}\n',
    },
    "GET /v1/admin/compliance/bundle?actor=ada&action=rule": {
      filename: "magnus-compliance-bundle.json",
      bundle: { payload: { schema_version: "magnus.compliance.v1" }, signature: { algorithm: "Ed25519" } },
    },
  });
  ctx.Blob = class FakeBlob { constructor(parts, opts) { this.text = parts.join(""); this.type = opts?.type || ""; } };
  const anchors = [];
  ctx.document = {
    createElement: tag => { const el = node({ tag }); el.click = () => {}; anchors.push(el); return el; },
    body: { append() {} },
  };
  ctx.URL.createObjectURL = blob => { downloads.push(blob); return `blob:mem/${downloads.length}`; };
  ctx.URL.revokeObjectURL = () => {};

  const el = await draw(ctx, "security");
  assert.match(el.html, /data-audit-ndjson/);
  assert.match(el.html, /data-compliance-export/);

  const filterForm = ctx.els.get("[data-audit-filter]");
  filterForm.fields = { actor: "ada", action: "rule" };
  await filterForm.onsubmit({ preventDefault() {}, target: filterForm });

  await ctx.els.get("[data-audit-ndjson]").onclick();
  await ctx.els.get("[data-compliance-export]").onclick();

  assert.equal(downloads.length, 2, "two export files generated");
  assert.equal(anchors[0].download, "magnus-audit.ndjson");
  assert.equal(downloads[0].type, "application/x-ndjson");
  assert.equal(downloads[0].text, '{"seq":1,"action":"rule"}\n');

  assert.equal(anchors[1].download, "magnus-compliance-bundle.json");
  assert.equal(downloads[1].type, "application/json");
  const parsed = JSON.parse(downloads[1].text);
  assert.equal(parsed.payload.schema_version, "magnus.compliance.v1");
  assert.equal(parsed.signature.algorithm, "Ed25519");
}

// 3. Admin > Operations renders Production readiness card cleanly and degrades when unavailable.
{
  const baseOps = {
    "GET /v1/admin/updates": { version: "0.2.5", automatic: false, available: false, desktop: { channels: [], everyone: "stable" } },
    "GET /v1/admin/backups": { every_hours: 24, keep_days: 14, files: [] },
    "GET /v1/admin/computers": { computers: [], capacity: { set_up: false } },
    "GET /v1/admin/health": { services: [{ name: "Server", up: true }], host: { cpus: 4, load: 0.2, memory_used: 0.3, disk_used: 0.1 } },
  };
  const ok = load("admin-ops.js", {
    ...baseOps,
    "GET /v1/admin/doctor": {
      version: "0.2.5",
      ready: false,
      pass: 3,
      warn: 1,
      fail: 1,
      checks: [
        { id: "database.event_log", area: "database", severity: "pass", summary: "Postgres up" },
        { id: "channel.whatsapp", area: "channels", severity: "fail", summary: "Missing <script>", remediation: 'Store "secret"' },
      ],
    },
  });
  const okEl = await draw(ok, "operations");
  assert.match(okEl.html, /data-ops-doctor/);
  assert.match(okEl.html, /Action needed/);
  assert.match(okEl.html, /3 pass · 1 warn · 1 fail/);
  assert.match(okEl.html, /&#60;script&#62;/);
  assert.ok(!okEl.html.includes("<script>"), "doctor summary must be HTML-escaped");

  const down = load("admin-ops.js", {
    ...baseOps,
    "GET /v1/admin/doctor": new Error("offline"),
  });
  const downEl = await draw(down, "operations");
  assert.ok(!downEl.html.includes("data-ops-doctor"), "operations omits doctor card when unavailable");
}

console.log("stage8 admin ROI/compliance/doctor UI check passed");
