# Stage 3: 1-Click Personal Remote MCP, Fail-Safe Risk Hints, OpenAPI 3.0/3.1 Importer, OAuth2 PKCE, and Bounded Pagination

Date: 2026-12-11

## Decisions

1. **Fail-safe risk classification (`crates/magnus/src/connectors.rs`, `consent.rs`, `connectors/routes.rs`):**
   - `suggested_risk(annotations)` now evaluates `destructiveHint == true` before `readOnlyHint`, so contradictory hints (`readOnlyHint: true` + `destructiveHint: true`) classify as `"irreversible"`.
   - Added `safe_risk_from_annotations(name, annotations)` tokenizing tool names on `['_', '-', '.', '/']` and returning `"irreversible"` whenever a tool name carries destructive/financial/write verbs (`delete`, `remove`, `drop`, `purge`, `transfer`, `charge`, `pay`, `send`, `email`, `post`, `publish`, etc.), `"reversible_write"` for mutation verbs (`create`, `update`, `edit`, `write`, `assign`, etc.) even if an untrusted remote server claimed `readOnlyHint: true`.
   - Updated `consent::tools_added` (`APP_TOOLS`) card routing so personal connectors route approval notifications to `c.owner` rather than only server owners.

2. **1-click personal remote MCP (`crates/magnus/src/connectors/personal_mcp.rs`, `connectors/routes.rs`):**
   - Added `POST /v1/me/connectors/mcp` (blocked for guests; rejects inline `token`/`client_id`) and `DELETE /v1/me/connectors/{name}` (owner-only, rejects generated HTTP connectors with `409 Conflict`, revokes & cleans up via `Kernel::app_gone`).
   - Enforces `magnus_adapter_proto::url_guard::validate_provider_url` against SSRF/IMDS/loopback unless explicitly allowed, locks `owner: Some(person.id)`, `audience: "public"`, and `label: "private+untrusted"`, discovers OAuth metadata or enumerates & screens non-OAuth tools (`app_tools`, `safe_risk_from_annotations`, `pin`, `Change::Consented`).

3. **OpenAPI 3.0 / 3.1 importer & `Definition::check` hardening (`crates/magnus/src/generated/openapi.rs`, `schema.rs`):**
   - Added `POST /v1/connectors/import-openapi` supporting JSON and YAML specs (`MAX_OPENAPI_BYTES = 2 MiB`, `OPENAPI_FETCH_TIMEOUT_SECS = 20s`), SSRF-guarded `spec_url` fetching, bounded local `#/...` `$ref` resolution (`MAX_REF_DEPTH = 16` with cycle detection), `servers[0].variables` expansion, security scheme mapping (`Bearer`, `Basic`, `Header`, `OAuth2Pkce`), method-based fail-closed risks, and cursor/page pagination auto-detection.
   - Added `Definition::check(allow_private)` enforcing `url_guard::validate_provider_url` on `base_url`, `authorize_url`, and `token_url` while rejecting IMDS regardless of `allow_private`.

4. **Generated OAuth2 PKCE (`crates/magnus/src/generated/oauth.rs`):**
   - Added `AuthKind::OAuth2Pkce` with `POST /v1/connectors/{name}/oauth/begin` and `/complete`, bounded pending flows (`PENDING_OAUTH_TTL_SECS = 900s`, `MAX_PENDING_GEN_OAUTH = 512`), loopback/public-origin redirect validation, and token exchange persisted in `SignInStore` under `AccountRef::primary(&person.id).name(&c.name)` so automatic refresh, disconnect, and kill-switch revocation work uniformly.

5. **Bounded pagination with cross-origin Link defense (`crates/magnus/src/generated/exec.rs`):**
   - Added `Pagination` (`Cursor`, `Page`, `LinkHeader`) constrained to `GET` operations, `MAX_PAGINATION_PAGES = 5`, `MAX_ANSWER_BYTES = 1 MiB`, loop detection (`seen_cursors`/`seen_links`), and strict `under_base(&nl, base)` enforcement on `Link` headers so cross-origin/IMDS redirects stop without fetching or leaking tokens.

## Verification Summary
- `cargo test --locked -p magnus --lib -- connectors:: generated:: consent`: all tests passed (`102 passed; 0 failed`).
- Full `magnus` `--lib` suite (`1,623 passed`, `1 ignored`, plus isolated re-run of `shared::coedit::records::tests::many_records_merge_in_linear_time` passed) and `--workspace --exclude magnus --lib --bins` (all crates passed, `0` failures).
- `cargo check --locked --tests --workspace`: passed across all 23 workspace crates.
- `ci/ratchet.sh clippy` (`2` warnings, at `ci/clippy-baseline`), `size`, `retired` (`261`, 0 regressions), `tokens` (`always_tools_bytes: 38945`, `chat_prompt_bytes: 5946`), `ci/no-scripts.sh`, `ci/*-check.sh`, and `desktop/tests/*-check.mjs`: all passed; `tests/invariants`, `.claude`, and `Cargo.lock` untouched.
