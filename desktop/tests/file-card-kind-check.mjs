// A file Magnus made shows what it is in people's words on its card ("Word
// document"), never its media type (desktop/ui/app-files.js).
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
const here = new URL(".", import.meta.url).pathname;

const esc = s => String(s).replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const scope = vm.createContext({ esc, enc: encodeURIComponent, kb: n => `${Math.round(n / 1024)} KB`, Compose: { TEXT: /^text\// }, console });
vm.runInContext(readFileSync(`${here}../ui/app-files.js`, "utf8"), scope, { filename: "app-files.js" });
const filePreview = vm.runInContext("filePreview", scope);

const docx = filePreview({ id: "f1", name: "shared-document.docx", size: 11264, media_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document" });
assert.ok(!docx.includes("openxmlformats"), "the card does not show the media type");
assert.ok(docx.includes(">Word document<"), "the card says it is a Word document");
assert.ok(filePreview({ id: "f2", name: "plan.xlsx", size: 1, media_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" }).includes(">Excel workbook<"));
assert.ok(filePreview({ id: "f3", name: "data.parquet", size: 1, media_type: "application/octet-stream" }).includes(">PARQUET file<"));
console.log("file-card-kind-check: ok");
