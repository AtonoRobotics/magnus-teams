// Regression tests for Tier 5 Phases 2–3:
//   - Native OS folder picker hook (Magnus.pickFolder + Browse folder button in computers.js)
//   - Outside-agent admission badge wiring
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";

const ROOT = path.resolve(import.meta.dirname, "..", "..");
const read = rel => fs.readFileSync(path.join(ROOT, rel), "utf8");

// Folder picker + outside-agent admitted badge wiring
assert.match(read("desktop/ui/bridge.js"), /async pickFolder\(\)/);
assert.match(read("desktop/ui/computers.js"), /data-act="local-browse-folder"/);
assert.match(read("desktop/ui/computers.js"), /Magnus\.pickFolder\(\)/);
assert.match(read("desktop/ui/outside-agents.js"), /data-outside-allowed/);

console.log("tier5-phases1-3-check: ok");
