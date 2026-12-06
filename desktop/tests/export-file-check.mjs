// Exporting what Magnus shows (desktop/ui/export-file.js): a drawn block
// offers PNG, PDF and Word, a magnus-html block PDF and PNG, and each sends
// its own source to the server, then saves the file the server made.
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";
const here = new URL(".", import.meta.url).pathname;

const made = [], saved = [], toasts = [];
const scope = vm.createContext({
  enc: encodeURIComponent, toast: m => toasts.push(m), console,
  Server: { exports: { make: async body => { made.push(body); return { id: "export_1", name: `made-by-magnus.${body.format}` }; } } },
  Magnus: { download: async (path, name) => { saved.push([path, name]); return `Downloads/${name}`; } },
});
vm.runInContext(readFileSync(`${here}../ui/export-file.js`, "utf8"), scope, { filename: "export-file.js" });
const ExportFile = vm.runInContext("ExportFile", scope);

const formats = html => [...html.matchAll(/data-block-export="(\w+)"/g)].map(m => m[1]);
assert.deepEqual(JSON.parse(JSON.stringify(formats(ExportFile.buttons("ui")))), ["png", "pdf", "docx"]);
assert.deepEqual(JSON.parse(JSON.stringify(formats(ExportFile.buttons("html")))), ["pdf", "png"]);

const button = format => ({ dataset: { blockExport: format }, disabled: false, listeners: {}, addEventListener(k, f) { this.listeners[k] = f; } });
const block = buttons => ({ querySelectorAll: () => buttons });
const ui = [button("png"), button("docx")];
ExportFile.wireBlock(block(ui), "ui", "stat label=Loads value=12");
await ui[1].listeners.click();
await new Promise(r => setTimeout(r, 0));
assert.deepEqual(JSON.parse(JSON.stringify(made.at(-1))), { format: "docx", title: "Made by Magnus", text: "```magnus-ui\nstat label=Loads value=12\n```\n" });
assert.deepEqual(saved.at(-1), ["/v1/exports/export_1", "made-by-magnus.docx"]);
assert.equal(toasts.at(-1), "Saved Downloads/made-by-magnus.docx");
assert.equal(ui[1].disabled, false, "the button is back once the file is saved");

const html = [button("pdf")];
ExportFile.wireBlock(block(html), "html", "<h1>Hi</h1>");
await html[0].listeners.click();
await new Promise(r => setTimeout(r, 0));
assert.deepEqual(JSON.parse(JSON.stringify(made.at(-1))), { format: "pdf", title: "Made by Magnus", html: "<h1>Hi</h1>" });

const cell = t => ({ textContent: ` ${t} ` });
const table = { querySelectorAll: () => [{ querySelectorAll: () => [cell("Week"), cell("Loads")] }, { querySelectorAll: () => [cell("1"), cell("12")] }] };
assert.deepEqual(JSON.parse(JSON.stringify(ExportFile.rowsOf(table))), [["Week", "Loads"], ["1", "12"]]);
console.log("export file ok");
