# Non-Blocking Staging for Reversible Work Writes & Unattended Auto Review Asks

## Choice
1. **Reversible work-connector writes are stageable**: `staging::classify_stageable` now classifies non-destructive, non-financial `Risk::ReversibleWrite` connector actions matching `create`/`update`/`comment`/`edit`/`assign`/`transition` (e.g., GitHub issues/PR comments, Linear/Jira/Notion/CRM updates) as `StageKind::MagnusHeld`. Payments, deletes, ACL changes, A2A, browser sign-ins, local exec, VM destination additions, and mail/calendar metadata mutations remain unstageable.
2. **Zero-stall staging on unattended Auto Review asks**: When an unattended run (`Scheduled`, `Review`, `WorkTurn`) receives `Verdict::Ask` from Auto Review for a stageable connector action, `asks::settle` immediately stages it as a Magnus-held/draft card and lets the run continue independent work instead of stalling for `UNWATCHED_ASK_WAIT_MINUTES = 30`. Non-stageable asks keep the 30-minute unattended wait.
3. **Agent compartmentalization guidance**: `instructions/agent.md` instructs Magnus to run open-web lookups before loading private data and to keep advancing independent work whenever an action is staged.

## Reason
Previously, reading any email/Slack message tainted a run with `private && untrusted`, causing every discovered non-message write to freeze the run on a `NewDestination` modal, and every unattended Auto Review ask to stall the run for 30 minutes. Staging reversible connector writes as Magnus-held cards preserves Invariants 4 & 6 (nothing executes without human approval, hash-verified at send time) while letting autonomous tasks finish the rest of their work.
