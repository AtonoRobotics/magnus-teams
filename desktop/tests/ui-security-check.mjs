// Verification checks for Stage 5 desktop UI & artifact security hardening.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";

const uiDir = path.resolve(import.meta.dirname, "..", "ui");
const fixturesDir = path.resolve(import.meta.dirname, "fixtures");

function loadUiModules() {
  const ctx = {
    console,
    URL,
    URLSearchParams,
    TextEncoder,
    TextDecoder,
    RegExp,
    Error,
    Object,
    Array,
    JSON,
    Math,
    Number,
    String,
    Boolean,
    Set,
    Map,
    location: { origin: "https://app.local" },
    document: {
      createElement: () => ({
        setAttribute() {},
        append() {},
        style: {},
        innerHTML: "",
        textContent: "",
      }),
    },
    window: null,
    globalThis: null,
    self: null,
  };
  ctx.window = ctx;
  ctx.globalThis = ctx;
  ctx.self = ctx;
  vm.createContext(ctx);

  const files = [
    ["rich-text.js", "RichText"],
    ["uispec.js", "UiSpec"],
    ["artifact-format.js", "ArtifactFormat"],
    ["artifact-render.js", "ArtifactRender"],
    ["compose.js", "Compose"],
    ["word-doc.js", "WordDoc"],
    ["sheet-doc.js", "SheetDoc"],
    ["slide-doc.js", "SlideDoc"],
  ];

  for (const [file, name] of files) {
    const code = fs.readFileSync(path.join(uiDir, file), "utf8");
    vm.runInContext(code, ctx, { filename: file });
    const exported = vm.runInContext(
      `typeof ${name} !== "undefined" ? ${name} : globalThis.${name}`,
      ctx,
    );
    if (exported !== undefined) {
      ctx[name] = exported;
    }
  }

  return ctx;
}

const ui = loadUiModules();
const catalog = JSON.parse(fs.readFileSync(path.join(fixturesDir, "ui-catalog.json"), "utf8"));
ui.UiSpec.setCatalog(catalog);

// 1. UiSpec: prototype pollution & top-level card type confusion must fail safely.
assert.throws(() => ui.UiSpec.compile('card type=office html="<img src=x>"'), /reserved/i);
assert.throws(() => ui.UiSpec.compile("card __proto__=bad"), /forbidden/i);
assert.throws(() => ui.UiSpec.compile("card constructor=bad"), /forbidden/i);
assert.throws(() => ui.UiSpec.compile("card prototype=bad"), /forbidden/i);
assert.throws(() => ui.UiSpec.compile("form title=X submit=S request=R\n  field name=a __proto__=bad"), /forbidden/i);
assert.equal(({}).bad, undefined);

const validForm = ui.UiSpec.compile("form title=X submit=S request=R\n  field name=email type=email");
assert.equal(validForm[0].type, "form");
assert.equal(validForm[0].fields[0].type, "email");

// 2. Compose: renderNative blocks office, rejects svg/javascript data URLs, sanitizes CSS vars.
const officeHtml = ui.Compose.renderNative([{ type: "office", html: "<img src=x onerror=alert(1)>" }]);
assert.ok(!officeHtml.includes("<img") && !officeHtml.includes("onerror"), "top-level office block must not render");

const nativeFileOffice = ui.Compose.renderNative(
  [{ type: "file", file: "doc.docx" }],
  { "doc.docx": { office: "<p>OfficeDoc</p>" } },
);
assert.ok(!nativeFileOffice.includes("<p>OfficeDoc</p>"), "renderNative must not render file office HTML");

const docFileOffice = ui.Compose.documentFor(
  [{ type: "file", file: "doc.docx" }],
  { "doc.docx": { office: "<p>OfficeDoc</p>" } },
);
assert.ok(docFileOffice.includes("<p>OfficeDoc</p>"), "documentFor allows sanitized file office HTML inside CSP iframe");

const badSvgHtml = ui.Compose.renderNative(
  [{ type: "image", file: "a.svg" }],
  { "a.svg": { image: "data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=" } },
);
assert.ok(!badSvgHtml.includes("data:image/svg+xml"), "SVG data URL must be rejected");

const badJsImgHtml = ui.Compose.renderNative(
  [{ type: "image", file: "b.png" }],
  { "b.png": { image: "javascript:alert(1)" } },
);
assert.ok(!badJsImgHtml.includes("javascript:"), "javascript: image URL must be rejected");

const badGalleryHtml = ui.Compose.renderNative(
  [{ type: "gallery", items: [{ file: "c.html", caption: "evil" }] }],
  { "c.html": { image: "data:text/html,<script>alert(1)</script>" } },
);
assert.ok(!badGalleryHtml.includes("data:text/html") && !badGalleryHtml.includes("<script"), "text/html gallery URL must be rejected");

const goodImgHtml = ui.Compose.renderNative(
  [{ type: "image", file: "ok.png" }],
  { "ok.png": { image: "data:image/png;base64,iVBORw0KGgo=" } },
);
assert.ok(goodImgHtml.includes("data:image/png;base64,iVBORw0KGgo="), "safe PNG data URL should render");

const styledDoc = ui.Compose.documentFor(
  [],
  {},
  "",
  undefined,
  {
    accent: "red; } body { background: url(https://evil.invalid); }</styl</stylee><script>alert(1)</script>",
    fg: "#2255aa",
  },
  "light",
);
assert.ok(!styledDoc.includes("</style><script>"), "CSS variable style-tag breakout must be stripped");
assert.ok(!styledDoc.includes("<script>"), "CSS variable script injection must be stripped");
assert.ok(!styledDoc.includes("url("), "CSS variable url( injection must be stripped");
assert.ok(styledDoc.includes("--fg:#2255aa;"), "Safe CSS variable color should remain");

// 3. WordDoc: heading level clamping + inert CSP on page().
const wordHtml = ui.WordDoc.html({
  blocks: [
    { type: "heading", level: 99, runs: [{ text: "High" }] },
    { type: "heading", level: 0, runs: [{ text: "Low" }] },
  ],
});
assert.ok(!wordHtml.includes("<h99"), "heading level > 6 must clamp");
assert.ok(!wordHtml.includes("<h0"), "heading level < 1 must clamp");
assert.ok(wordHtml.includes("<h6>") && wordHtml.includes("<h1>"));

const wordPage = ui.WordDoc.page({ blocks: [{ type: "para", runs: [{ text: "Safe" }] }] });
assert.ok(
  wordPage.includes('http-equiv="Content-Security-Policy"') && wordPage.includes("default-src 'none'"),
  "WordDoc.page must emit inert CSP",
);

// 4. SheetDoc: huge range formula guard (MAX_RANGE_CELLS) + inert CSP on page().
assert.equal(ui.SheetDoc.value([["1", "2"]], "SUM(A1:B1)"), 3);
assert.equal(ui.SheetDoc.value([["1"]], "SUM(A1:ZZZ999999)"), null);
const sheetPage = ui.SheetDoc.page({ sheets: [{ name: "Sheet1", rows: [["1"]] }] });
assert.ok(
  sheetPage.includes('http-equiv="Content-Security-Policy"') && sheetPage.includes("default-src 'none'"),
  "SheetDoc.page must emit inert CSP",
);

// 5. SlideDoc: inert CSP on page().
const slidePage = ui.SlideDoc.page({ slides: [{ layout: "text", title: "Deck", text: "Slide" }] });
assert.ok(
  slidePage.includes('http-equiv="Content-Security-Policy"') && slidePage.includes("default-src 'none'"),
  "SlideDoc.page must emit inert CSP",
);

// 6. Static UI module hardening assertions.
const readUi = (name) => fs.readFileSync(path.join(uiDir, name), "utf8");

const artifactsSrc = readUi("artifacts.js");
assert.match(artifactsSrc, /INERT_CSP/);
assert.match(artifactsSrc, /default-src 'none'/);
assert.match(artifactsSrc, /withInertCsp/);
assert.match(artifactsSrc, /<!doctype\\b\[\^>\]\*>/);
const inertFnMatch = artifactsSrc.match(/function withInertCsp[\s\S]*?\n  \}/);
assert.ok(inertFnMatch && !inertFnMatch[0].includes("<head\\b"), "withInertCsp must prepend after leading doctype rather than matching comment <head>");
assert.match(artifactsSrc, /SAFE_IMG_MIME/);
assert.match(artifactsSrc, /f\.setAttribute\("sandbox",\s*"allow-same-origin allow-modals"\)/);
assert.match(artifactsSrc, /esc\(a\.version\)/);

const paymentsSrc = readUi("payments.js");
assert.match(paymentsSrc, /Compose\.safeUrl/);
assert.match(paymentsSrc, /noopener noreferrer/);

const adminSecSrc = readUi("admin-security.js");
assert.match(adminSecSrc, /Compose\.safeUrl/);

const passwordSrc = readUi("password.js");
assert.match(passwordSrc, /otpauth:\\\/\\\/totp\\\//i);

const connectWebSrc = readUi("connect-web.js");
assert.match(connectWebSrc, /http:|https:/);
assert.match(connectWebSrc, /startsWith\("#"\)/);

const bridgeSrc = readUi("bridge.js");
assert.match(bridgeSrc, /startsWith\("\/v1\/"\)/);
assert.match(bridgeSrc, /x-magnus-client/);

const composedFramesSrc = readUi("composed-frames.js");
assert.match(composedFramesSrc, /MAX_VIEW_CALLS/);
assert.match(composedFramesSrc, /Compose\.safeUrl\(marker\.dataset\.proseUrl\)/);

const htmlFrameSrc = readUi("html-frame.js");
assert.match(htmlFrameSrc, /e\.source\s*!==\s*window\.parent/);

console.log("ui-security-check ok");
