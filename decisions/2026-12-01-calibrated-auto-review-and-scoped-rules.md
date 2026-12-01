# Calibrated Auto Review, Scoped Reversible Allow Rules, and VM Destination Packs

## Choice
1. **Propagate verified human intent to surrogate credential reviews**: `Kernel::review_credential_use` now looks up the person's most recent active `Running` run and passes its verified `asked_text(ASKED_BY)` (`Source::Person` / `Source::Schedule` only, never model-authored goals) into Auto Review and its cache key instead of `""`.
2. **Narrow `is_reviewed_send` for private reversible writes**: Private-audience (`Audience::Private`), reversible (`Risk::ReversibleWrite`) writes covered by a standing grant or user-created schedule no longer pay two redundant LLM review calls; all external/internal sends and all `Irreversible`/`Financial` actions remain reviewed.
3. **Calibrate Auto Review `SYSTEM` prompt**: Instruct Auto Review to distinguish reversible actions serving the person's request or standing schedule/grant from hard-to-undo external sends.
4. **Scoped `Effect::Allow` rules & faster reversible trust graduation**: `rules::compile` now supports `*:reversible` (compiling to `resource.risk == "reversible_write"` in Cedar, never matching `irreversible` or `financial`), org/repo prefix wildcards (`org/*`), and subdomain wildcards (`*.domain.example`). Reversible write approvals graduate into rule suggestions after 2 approvals (irreversible remains 3).
5. **Curated VM destination packs**: Added opt-in host packs (`github-api`, `dev-registries`, `docs-common`) in `computer::egress::policy` and `Kernel::add_computer_destination_pack`.

## Reason
Standing schedules, grants, and credentialed VM requests were hitting unnecessary approval prompts and `403`s because Auto Review received empty user intent and treated reversible private writes identically to irreversible external sends, while `Effect::Allow` rules required per-tool exact destinations. None of these changes weaken Invariants 1–8.
