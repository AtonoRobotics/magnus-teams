// An artifact's page, made the way the server's offline browser makes it
// (crates/magnus/src/artifact/page.rs): the spec compiler, Compose and the
// artifact renderer as plain scripts, run in that order in one scope.
import { readFileSync } from "node:fs";
import vm from "node:vm";
import assert from "node:assert";
const here = new URL(".", import.meta.url).pathname;
const scope = vm.createContext({ location: { origin: "null" }, console });
for (const f of ["uispec.js", "compose.js", "artifact-render.js"]) vm.runInContext(readFileSync(`${here}../ui/${f}`, "utf8"), scope, { filename: f });
vm.runInContext(`UiSpec.setCatalog(${readFileSync(`${here}fixtures/ui-catalog.json`, "utf8")})`, scope);
const page = src => vm.runInContext(`ArtifactRender.documentOf(${JSON.stringify(src)})`, scope);
const view = src => JSON.parse(vm.runInContext(`JSON.stringify(ArtifactRender.viewOf(${JSON.stringify(src)}))`, scope));

const source = "# Q3 review\n\nRevenue grew **12%**.\n\n```magnus-ui id=k\nstat label=Revenue value=52 unit=M\n```\n\n## Next\n- Two accounts\n";
assert.deepStrictEqual(view(source).map(c => c.type), ["markdown", "stat", "markdown"], "prose and blocks, in order");
const html = page(source);
assert.match(html, /^<!doctype html>/, "a whole page");
assert.match(html, /Content-Security-Policy[^>]*default-src 'none'/, "nothing in it loads or runs");
assert.ok(html.includes("Q3 review") && html.includes("Revenue") && html.includes("Two accounts"), "every part is drawn");
assert.match(html, /@media print \{[^}]*\.table-csv-btn[^}]*\{ display: none !important; \}/, "a printed page or PDF has no copy buttons in it");
assert.ok(!page("# Hi\n<script>alert(1)</script>").includes("<script>alert"), "what was written is text, never markup");
assert.deepStrictEqual(view("```magnus-html\n<p>x</p>\n```\n"), [], "a page block is an answer's, not an artifact's");
console.log("artifact render ok");
