# Phase 2: Unified Today Brief, Channel Morning Digest, NativeDraft Edit & Send, and "Edits Teach"

## Choices
1. **Split `staging` into focused submodules and bind in-app `NativeDraft` edits through the gate (`crates/magnus/src/staging/{mod.rs, routes.rs, send.rs, plan.rs}`)**:
   - Replaced the monolithic `crates/magnus/src/staging.rs` with `< 350`-line submodules and added `#[serde(alias = "send_edited")]` on `Resolution::Edited`.
   - When a person edits a provider-held `StageKind::NativeDraft` (`google-gmail__send_draft`, `microsoft-outlook__send_draft`) in Magnus and clicks Send, `update_staged_draft` runs `{app}__update_draft` through the kernel boundary gate first (under a human `once` approval on a fresh step id), re-reads `read_destinations` (`get_draft`), updates `item.shown`, `item.hash`, and `item.provenance`, and then executes `send_staged` against the freshly bound hash.
   - `desktop/ui/briefing-card.js` (`BriefingCard.editableFields`) populates editable fields on `stagedDraftCard` from both `st.shown` (`recipients` + `content`) and `st.input` while hiding internal fields like `draft_id`, and `BriefingCard.resolveStagedClick` unifies staged draft actions across `#detail`, `#/inbox`, and `#/briefing`.

2. **Unified `BriefingCard` and Today-at-a-glance home strip (`desktop/ui/briefing-card.js`, `nova-pages.js`, `app-inbox.js`, `discover.js`)**:
   - Fixed a production mismatch where `GET /v1/briefing` returned `{ stats: { ... }, overdue_commitments: [...] }` while `briefingCard()` in `app-inbox.js` read flat top-level fields.
   - Consolidated summary/stat rendering in `BriefingCard` and surfaced `BriefingCard.todayHeroHtml()` inside `Discover.heroHtml()` whenever approvals, staged drafts, noticed `#/you` facts, or overdue commitments wait on the signed-in person.

3. **Opt-in Morning Brief channel delivery (`crates/magnus/src/morning_brief.rs`, `settings.rs`, `channels/deliver.rs`)**:
   - Added `"morning_brief_channel": "none" | "slack" | "telegram"` to personal preferences (configurable on `#/briefing` and in `Settings › Notifications`).
   - `channels::deliver::sweep` calls `morning_brief::maybe_deliver`, sending a concise server-synthesized Morning Brief once per local calendar day within `MORNING_BRIEF_WINDOW_MINUTES` (`60`) of `working_hours.start`, outside quiet hours, persisted via `channels::Change::Delivered { entry: "morning_brief:{date}" }`.

4. **"Edits Teach" (`crates/magnus/src/onboarding/edits_teach.rs`)**:
   - Human edits on staged sends (`staging/routes.rs`) and pending approvals (`inbox.rs`) feed `Kernel::observe_edit`.
   - One edit is treated as a one-off exception; once `>= MIN_NOTICED_SOURCES` (`2`) independent edits exhibit the same greeting, sign-off, brevity cut (`>= 30%` shorter), em-dash removal, bullet-to-prose rewrite, or added `Cc` address, Magnus emits `Ev::FactNoticed` with the real edited items as sources so the person can `Keep` or mark `Wrong` on `#/you`.

## Reason
Daily habit loops require zero-friction follow-through: opening Magnus or receiving a morning Slack/Telegram brief immediately surfaces waiting decisions and staged drafts, editing a Gmail/Outlook draft in-app works end-to-end without leaving Magnus or bypassing boundary read-back, and repeated human edits teach Magnus the user's voice with explicit consent on `#/you`.
