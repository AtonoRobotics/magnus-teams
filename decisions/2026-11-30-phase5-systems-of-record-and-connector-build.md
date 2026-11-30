# Phase 5: Brokered Drive/Docs/Sheets, Stripe/Xero/QuickBooks, Reversible Shopify Draft Writes, and Upgraded `connector_build`

## Choice

1. **Brokered Google Drive + Docs + Sheets (`brokered/drive`, `catalog/google-drive.toml`)**:
   - Replaced the remote Google Drive endpoint (`drivemcp.googleapis.com`) with a dedicated per-person microVM server (`magnus-drive`) speaking Google Drive v3, Google Docs v1, and Google Sheets v4 over `magnus-brokered-google`.
   - Tools cover `search_files`, `list_recent_files`, `get_file_metadata`, `read_file_content`, `create_file`, `create_folder`, `read_document`, `append_document_text`, `read_sheet_values`, `append_sheet_rows`, and `update_sheet_values` (`reach = "self"`, write tools classified `reversible_write` because nothing is shared externally).
   - Included `google-drive` in the 1-click Google Workspace suite OAuth (`also = ["google-gmail", "google-calendar"]` and `desktop/ui/onboarding.js`).

2. **Finance & Billing Systems of Record (`brokered/stripe`, `brokered/xero`, `brokered/quickbooks`)**:
   - Added static musl brokered MCP servers and catalog manifests for **Stripe** (`get_balance`, `list_customers`, `list_charges`, `list_subscriptions`, `list_invoices`, `create_draft_invoice`), **Xero** (`list_organisations`, `list_accounts`, `list_contacts`, `list_invoices`, `get_profit_and_loss`, `create_draft_invoice`), and **QuickBooks** (`get_company_info`, `list_customers`, `list_invoices`, `get_profit_and_loss`, `create_draft_invoice`).
   - Draft invoice creation (`status = draft` / `ACCREC DRAFT`) is `reversible_write` (`reach = "self"`); finalizing or sending an invoice is deliberately withheld so finance writes remain human-reversible drafts.

3. **Reversible Shopify Back-Office Draft Writes (`brokered/shopify`, `catalog/shopify.toml`)**:
   - Added `list-draft-orders`, `create-draft-order`, `update-order-note`, and `add-order-tags` (`reversible_write`, `reach = "self"`), keeping customer PII fields absent from all GraphQL queries and mutations while allowing operators to stage wholesale restock drafts and tag/annotate orders.

4. **Modular `crates/magnus/src/generated/` & Org Publishing**:
   - Replaced `crates/magnus/src/generated.rs` with `crates/magnus/src/generated/{mod.rs, schema.rs, exec.rs, publish.rs, generated_tests.rs}`.
   - Extended `Definition` with backward-compatible `AuthKind` (`none`, `bearer`, custom `header`, `basic`), explicit write tool `risk` (`reversible_write` vs `irreversible`), declarative `read_back` validated via `ReadBack::fault`, and `structuredContent` JSON parsing on responses.
   - Added `POST /v1/connectors/{name}/share` (promoting a personal custom connector into a shared project the caller owns) and audited `POST /v1/admin/connectors/{name}/publish` (`Admin › Connectors` `Publish to org`), strictly scoped to the caller's own personal custom connectors so another person's personal connectors and vault tokens remain invisible (`secret_scope`).

## Reason

Closing the document/spreadsheet and finance/e-commerce system-of-record gaps lets Magnus complete real cross-tool operational loops (CRM + Docs/Sheets + Billing + Storefront drafts) inside hardware-enforced brokered microVMs, while upgrading `connector_build` lets teams connect long-tail vertical REST systems cleanly and promote vetted definitions to shared projects or the organisation without leaking personal credentials.
