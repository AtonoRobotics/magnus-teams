// An item opened in the side panel (a document, a task, a file) has one slim
// row above it: back to its list by name, its title and Close. The row of
// tabs is for moving between the lists, not above an opened item (owner,
// 2026-12-06: "The pill navigation above the document is large and
// obtrusive").
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const src = readFileSync(new URL("../ui/app-panel.js", import.meta.url), "utf8");
const titles = src.match(/^const PANEL_TITLES = .*$/m)[0], parents = src.match(/^const PANEL_TAB_PARENT = .*$/m)[0];
const from = src.indexOf("  const backTo = "), to = src.indexOf("  const headHtml = ");
const head = (kind, id) => vm.runInNewContext(`${titles}\n${parents}\nconst esc=String, panelTabs=k=>"<nav class=\\"panel-tabs\\">"+k+"</nav>";\n(()=>{${src.slice(from, to)}\nreturn {backBtn, tabsHtml};})()`, { kind, id });

const doc = head("artifact", "a1");
assert.equal(doc.tabsHtml, "", "no tabs above an opened document");
assert.match(doc.backBtn, /data-panel-back="files">← Files</, "back names the list it goes to");
assert.match(head("task", "t1").backBtn, /← Tasks</);
assert.match(head("files", "").tabsHtml, /panel-tabs/, "a list keeps the tabs");
console.log("panel-item-nav-check: ok");
