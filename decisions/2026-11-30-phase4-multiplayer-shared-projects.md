# Phase 4: Multiplayer Shared Projects (`shared_report`, Thread-Move Chips & `@<Member>'s Magnus`)

## Choices
1. **Personal routines reporting into shared projects (`crates/magnus/src/shared/report.rs`, `channels/slack/report.rs`, `desktop/ui/routine-catalogue.js`)**:
   - Added `shared_report` to `Family::ReportChannel` (`Risk::Irreversible`, `Audience::Internal`), offered dynamically to any person who collaborates (`Role > Guest`) in at least one shared project.
   - Because `shared_report` runs through the standard boundary gate, any routine that read untrusted content alongside private data pauses for its author's Inbox approval (Invariant 4), and clean runs still pass the outgoing classifier, Auto Review, and `scrub_check` before posting into the target shared channel as `<Member>'s Magnus`.
   - Added a `"Post report to shared project"` selector in `RoutineCatalogue` alongside Slack's report channel toggle.

2. **Live thread-move status chips and long-work thread placement (`shared/mod.rs`, `shared/member_view.rs`, `shared/reply.rs`, `desktop/ui/shared-conversation.js`)**:
   - Extended `Ledger::awaited_in` and `MemberView::work` so personal-agent channel asks (`Change::Whisper` + `Change::AnswerAwaited`) surface live `Work` cards on their asking message for all channel collaborators.
   - Updated `reply::spawn_reply_watcher` to compute `conversation::placement(thread, asked, is_long(...))` on completion so work lasting `>= 20s` or `>= 3` steps posts into the asking message's thread instead of cluttering the main channel, paired with a live `Moved to thread` chip in `sharedExtras`.

3. **Opt-in `@<Member>'s Magnus` peer asks (`crates/magnus/src/shared/ask_peer.rs`, `shared/routes.rs`, `inbox.rs`, `desktop/ui/shared-chat.js`, `desktop/ui/composer-commands.js`, `desktop/ui/app-inbox.js`)**:
   - Mentioning `@<Name>'s Magnus` in a shared conversation never runs the target collaborator's agent unapproved; it queues a `peer_ask` decision card in that collaborator's Inbox (`DECISION_KINDS`).
   - Approving `"answer"` starts the target collaborator's own personal Magnus with `Label { untrusted: true, private: true }` (quoting the collaborator's prompt inside `<collaborator_request>`), and the resulting reply still passes `checked_send` before posting to the asking message's thread.

## Reason
Shared projects stay simple—one shared chat where every person keeps their own Magnus and their own access—while supporting scheduled shared reporting, uncluttered main channels during multi-step work, and explicit consent-gated cross-collaborator queries.
