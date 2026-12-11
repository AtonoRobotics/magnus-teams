# Stage 2: Typed `DestinationPattern`, Verified Cedar Rule Compiler, and 1-Click Approval Graduation

Date: 2026-12-11

## Decisions

1. **Typed destination pattern ADT and blocklists (`crates/magnus/src/rule_patterns.rs`):**
   - Replaced ad-hoc string/substring wildcard parsing with `DestinationPattern` (`Exact`, `EmailDomain`, `HostSubdomain`, `PathPrefix`) validated by `DestinationPattern::parse(raw, effect)`.
   - On `Effect::Allow`, rejects consumer freemail providers (`@gmail.com`, `@outlook.com`, `@icloud.com`, `@proton.me`, etc.), multi-tenant SaaS/cloud hosts (`*.amazonaws.com`, `*.github.com`, `*.vercel.app`, etc.), two-label public ccTLD suffixes (`@co.uk`, `*.com.au`), unsupported arbitrary globs, and control characters; `Effect::Ask` and `Effect::Block` remain permitted to name them so restrictive rules never weaken.
   - Normalized wire representation in `Compiled.destinations` stays backward-compatible with event-log replay (`Exact`, `@domain`, `*.domain`, `prefix/*`).

2. **Hardened Cedar emission, inline compiler self-verification, and dual matching (`rules.rs`, `rule_patterns.rs`):**
   - `DestinationPattern::to_cedar_clause()` emits bounded Cedar `like` clauses rejecting multi-`@` smuggling (`!(context.destination like "*@*@*")`), userinfo/paths inside host wildcards (`!*@*`, `!*/*`, `!*:*`), and nested/dot-dot traversal inside prefix wildcards (`!*/*/*`, `!*..*`, `!*@*`).
   - Every newly compiled `Effect::Allow` rule passes inline `verify_compiled(...)`, evaluating synthetic positive and adversarial negative probes against the compiled Cedar policy before persistence.
   - `rules::allow_covers` and `/v1/rules/suggestions` enforce both `policy::rule_covers` and deterministic `compiled_destinations_match`.

3. **Server-recomputed 1-click pattern proposals and graduation (`asks.rs`, `inbox.rs`, `rules.rs`, desktop UI):**
   - `asks::card` computes up to `MAX_PATTERN_PROPOSALS = 3` (`exact`, uniform safe `domain:`/`host:`/`prefix:`, and `reversible_group` `*:reversible` for non-computer/non-local reversible writes) in `always_patterns`; `asks` that are financial, payment, or untrusted-computer `one_action_only` emit `[]`.
   - `POST /v1/inbox/{id}/resolve` (`inbox::respond`) rejects `scope == "always"` when `edited_input` is present and validates `pattern_id` by recomputing `propose_for_ask` from server-held card fields, refusing forged or unrecognized patterns.
   - `GET /v1/rules/suggestions` graduates repeated non-financial approvals across `>= 2` distinct recipients sharing a safe corporate domain or prefix while never suggesting public email domains.
   - Desktop/Mobile Inbox (`desktop/ui/asks.js`, `app-inbox.js`, `rules.js`, `pages.css`) surfaces safe 1-click `.ask-pattern-btn` chips while preserving high-risk confirmation modals (`data-risk`) and edited-input scope downgrade to `once`.

## Verification Summary
- `cargo test --locked -p magnus --lib -- --test-threads=4`: 1,618 passed + `many_records_merge_in_linear_time` re-run passed (1 ignored snapshot printer; 0 failures).
- `desktop/tests/*-check.mjs`: all checks passed including new `rule-patterns-check.mjs`, `asks-check.mjs`, `tier4-phase1-check.mjs`, and `stylesheet-check.mjs` (`14 sheets, 1808 rules`).
- `cargo check --locked --tests --workspace`, `cargo test --locked --workspace --exclude magnus --lib --bins`, `ci/ratchet.sh clippy/size/retired/tokens`, `ci/no-scripts.sh`, and `ci/*-check.sh`: verified clean.
