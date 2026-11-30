// Phase 5 regression check: Google Workspace suite OAuth includes Google Drive,
// catalog includes brokered Stripe/Xero/QuickBooks/Drive and reversible Shopify draft writes,
// and Admin › Connectors renders own_generated custom connectors with Publish to org.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const rootDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const uiDir = path.join(rootDir, "desktop/ui");
const catalogDir = path.join(rootDir, "catalog");
const readUi = f => fs.readFileSync(path.join(uiDir, f), "utf8");
const readCatalog = f => fs.readFileSync(path.join(catalogDir, f), "utf8");
const esc = s => String(s ?? "").replace(/[&<>"']/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

// 1. Onboarding suite OAuth includes google-drive alongside Gmail and Calendar.
{
  const onb = readUi("onboarding.js");
  assert.match(onb, /\["google-gmail",\s*"google-calendar",\s*"google-drive"\]/, "Google Workspace suite OAuth includes google-drive");
}

// 2. Catalog manifests verify brokered Google Drive, Stripe, Xero, QuickBooks, and Shopify reversible draft writes.
{
  const drive = readCatalog("google-drive.toml");
  assert.match(drive, /kind = "brokered"/, "google-drive.toml uses brokered microVM");
  assert.match(drive, /read_document\s*=\s*"read"/, "google-drive.toml exposes Docs read_document");
  assert.match(drive, /append_sheet_rows\s*=\s*"reversible_write"/, "google-drive.toml exposes Sheets append_sheet_rows");

  const shopify = readCatalog("shopify.toml");
  assert.match(shopify, /create-draft-order\s*=\s*"reversible_write"/, "shopify.toml exposes create-draft-order as reversible_write");
  assert.match(shopify, /update-order-note\s*=\s*"reversible_write"/, "shopify.toml exposes update-order-note as reversible_write");
  assert.match(shopify, /add-order-tags\s*=\s*"reversible_write"/, "shopify.toml exposes add-order-tags as reversible_write");

  for (const [file, tool] of [
    ["stripe.toml", "create_draft_invoice"],
    ["xero.toml", "create_draft_invoice"],
    ["quickbooks.toml", "create_draft_invoice"],
  ]) {
    const src = readCatalog(file);
    assert.match(src, /kind = "brokered"/, `${file} is brokered`);
    assert.match(src, new RegExp(`${tool}\\s*=\\s*"reversible_write"`), `${file} exposes ${tool} as reversible_write`);
  }
}

// 3. Admin › Connectors renders `Your custom connectors` and wires `Publish to org` -> `Server.admin.publishConnector`.
{
  let published = null;
  let painted = "";
  let sectionFn = null;
  const fakeEl = {
    innerHTML: "",
    querySelector: () => null,
    onchange: null,
    onclick: null,
  };
  const ctx = vm.createContext({
    esc,
    $: () => ({ onclick: null, onsubmit: null }),
    paint: (_el, html) => { painted = html; },
    toast: () => {},
    Channels: { slackAdmin: async () => {} },
    AdminState: { sections: new Map() },
    registerAdminSection: (name, fn) => {
      if (name === "connectors") sectionFn = fn;
    },
    Server: {
      admin: {
        connectors: async () => ({
          connectors: [],
          own_generated: [{
            name: "erp-sync-1a2b3c4d",
            title: "ERP Sync",
            description: "Sync orders",
            base_url: "https://erp.example.com/v1",
            tools: 2,
            needs_credential: true,
          }],
        }),
        publishConnector: async name => {
          published = name;
          return { name: "custom-erp-sync", needs_credential: true };
        },
      },
    },
  });
  vm.runInContext(readUi("admin-connectors.js"), ctx);
  assert.ok(sectionFn, "connectors admin section registered");
  await sectionFn(fakeEl);
  assert.match(painted, /data-own-generated/, "renders own_generated custom connectors section");
  assert.match(painted, /data-connector-publish/, "renders Publish to org button");

  await fakeEl.onclick({
    target: {
      matches: sel => sel === "[data-connector-publish]",
      closest: sel => (sel === "[data-connector]" ? { getAttribute: () => "erp-sync-1a2b3c4d" } : null),
    },
  });
  assert.equal(published, "erp-sync-1a2b3c4d", "clicking Publish to org calls Server.admin.publishConnector");
}

console.log("phase5-connectors-check: ok");
