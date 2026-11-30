# Phase 3: Unified Multi-Account Connector Slots (`AccountSlot`)

## Choices
1. **First-class `AccountSlot` in `SignInStore` and vault naming (`crates/magnus/src/connectors/sign_in_store.rs`, `standing.rs`, `forget.rs`)**:
   - Extended vault sign-in keys to `connector_<app>__<owner>[__<slot>]` via `AccountSlot` (`[a-z0-9][a-z0-9._-]{0,47}`), leaving the primary slot unslotted (`None`) so every existing vault entry and replay stays 100% compatible without migration.
   - `SignInOwner::parse_slot`, `forget::their_sign_in`, `end_sign_ins_of`, `shares_grant`, and `catalog_withdrawal` recognize both unslotted and slotted sign-ins so account erasure, workspace deletion, and catalog withdrawal revoke every slot cleanly.
   - `GET /v1/connectors` and `GET /v1/connectors/{name}` expose `"accounts": [...]` (`slot`, `account`, `store`, `state`, `connected_at`), `POST /v1/connectors/{name}/sign-in` accepts `slot`, and `DELETE /v1/connectors/{name}/connection?slot=<slot>` disconnects an individual slot.

2. **Shopify multi-store unified onto `AccountSlot` (`crates/magnus/src/connectors/store.rs`, `store_privacy.rs`)**:
   - Connecting an additional store under a `store_domain` app automatically assigns an `AccountSlot` from the store subdomain when a different primary store is already connected, and `Transport::Brokered` fences each slot's microVM to its own `connection_store`.
   - `shop/redact` webhooks disconnect only the matching store slot(s).

3. **Kernel-enforced `account_slot` routing, per-routine `allowed_accounts`, and `StagedItem` account provenance (`shared/sign_in.rs`, `boundary.rs`, `boundary/call.rs`, `authorised_read.rs`, `staging/mod.rs`)**:
   - Added append-only `Ev::ScheduleAccountsSet` (`Arrangements::allowed_accounts`), configurable on `POST /v1/schedules` and `PATCH /v1/schedules/{id}`.
   - `Kernel::action_app_owner` resolves per-call `input["account_slot"]` (stripping `account_slot` before forwarding MCP arguments), auto-routes single-slot routines, and hard-denies cross-account calls at the boundary gate (`boundary.rs` and `authorised_read.rs`).
   - `StagedItem.account` stamps the originating connected account onto staged drafts and `GET /v1/staged` so `stagedDraftCard` shows exactly which account will send.

## Reason
Operators routinely hold personal and work accounts (or multiple client workspaces/stores) on the same provider. Making `AccountSlot` a single kernel primitive isolates tokens, refresh locks, brokered microVM egress, routine permissions, and staged draft provenance without duplicating per-provider logic.
