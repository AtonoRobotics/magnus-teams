// A Word, Excel or PowerPoint file opens in the side panel, drawn from what
// the server read back (GET /v1/files/{id}/view), not as "download it".
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const ctx = { URL, location: { origin: "https://magnus.example" } };
vm.runInNewContext(readFileSync(new URL("../ui/compose.js", import.meta.url), "utf8") + ";globalThis.renderer=Compose;", ctx);
const { documentFor } = /** @type {any} */ (ctx).renderer;

const files = { "plan.docx": { office: "<h1>Logistics pilot</h1><table><tr><td>Week</td></tr></table>" } };
const page = documentFor([{ type: "file", file: "plan.docx" }], files, "", { chars: 1000, rows: 10 });
assert.ok(page.includes("<h1>Logistics pilot</h1>"), "the document's heading is drawn");
assert.ok(page.includes("<td>Week</td>"), "its table is drawn");
assert.ok(!page.includes("cannot be shown here"), "it is not sent away to be downloaded");

const panel = readFileSync(new URL("../ui/app-panel.js", import.meta.url), "utf8");
assert.match(panel, /isOfficeFile\(f\.name\)\) files\[f\.name\] = \{ office: \(await Server\.files\.view\(id\)\)\.html \}/, "the panel asks the server to read an Office file");
console.log("office-file-panel-check: ok");
