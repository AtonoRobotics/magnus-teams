// The new-conversation hero and the Explore page (desktop/ui/discover.js):
// the hero's ways in, and Explore's ideas, apps and routines from the
// routine catalogue.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);

let setupOpened = 0;
const sandbox = {
  esc,
  enc: encodeURIComponent,
  icon: k => `<svg data-icon="${k}"></svg>`,
  paint: (el, html) => { el.innerHTML = html; },
  App: { me: { name: "Alex Rivera" }, seq: 1, appSearch: null },
  Resources: {
    read: async () => [
      { name: "google-gmail", title: "Gmail", state: "connected", for_you: true },
      { name: "github", title: "GitHub", state: "available", for_you: true },
    ],
  },
  RoutineCatalogue: {
    load: async () => [],
    teaserHtml: n => `<section class="routine-teaser">first ${n}</section>`,
  },
  location: { hash: "#/chat/new" },
  openSetupWizard: async () => { setupOpened++; },
  Event: class { constructor(type) { this.type = type; } },
};
sandbox.globalThis = sandbox;
vm.runInNewContext(readFileSync(join(here, "../ui/discover.js"), "utf8") + "\nglobalThis.Discover = Discover;", sandbox);
const { Discover } = sandbox;

// 1. The hero greets the person and offers its ways in: apps, routines, how Magnus works.
const hero = Discover.heroHtml();
assert.match(hero, /Hello, Alex/);
assert.match(hero, /href="#\/library"/);
assert.match(hero, /href="#\/routines"[^>]*>.*Browse routines/s);
assert.match(hero, /data-open-setup/);
assert.match(hero, /1\. Give a goal/);
assert.match(hero, /3\. Pauses for your OK/);
assert.doesNotMatch(hero, /data-open-discovery|hello-card|hero-tab/, "the hero has no starter cards or wizard of its own");

// 2. The hero's setup guide opens; anything else is the chat's own click.
let prevented = 0;
const handled = Discover.handleHeroClick({ target: { closest: sel => (sel === "[data-open-setup]" ? {} : null) }, preventDefault: () => { prevented++; } });
assert.equal(handled, true);
assert.equal(prevented, 1);
assert.equal(setupOpened, 1);
assert.equal(Discover.handleHeroClick({ target: { closest: () => null }, preventDefault() {} }), false);

// 3. Explore shows the connected apps and a few routines from the catalogue.
const main = { innerHTML: "", onclick: null, oninput: null };
await Discover.show(main);
assert.match(main.innerHTML, /Explore what Magnus can do/);
assert.match(main.innerHTML, /\(1 connected\)/);
assert.match(main.innerHTML, /Gmail/);
assert.match(main.innerHTML, /GitHub/);
assert.match(main.innerHTML, /<section class="routine-teaser">first 4<\/section>/);

// 4. The ready-made list the catalogue replaced is gone.
const src = readFileSync(join(here, "../ui/discover.js"), "utf8");
assert.doesNotMatch(src, /explore-card|data-exp-cat|openDiscoveryWizard/);

console.log("discover check passed");
