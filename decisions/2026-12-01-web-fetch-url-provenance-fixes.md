# Fix `web_fetch` URL Provenance False Denials

## Choice
Fixed five false-denial bugs in `crates/magnus/src/web_reads.rs` while keeping model-fabricated URLs under `private && untrusted` strictly denied (Invariant 4):
1. Included `WebRead::Research` (`research_web`) in `is_source()` so URLs returned by `research_web` can be fetched by `web_fetch`.
2. Switched `web_sources()` from `words.asked(...)` to `words.said_lately(WEB_SOURCES_TRUST, RECENT_THREAD_MESSAGES_MAX)` (`40`) so URLs written by the person in earlier turns of the same conversation remain valid sources.
3. Extended `returned()` and `tool_texts()` via `context_runs()` to include earlier turns in the same chat thread (matching how taint carries across turns of a thread).
4. Improved `appears_in()` with `extract_token_url()` to recognize exact URLs inside JSON fields (`"url":"https://..."`), HTML attributes (`href="https://..."`), markdown links with spaces (`[click here](https://...)`), Slack links (`<https://...|label>`), and sentences with trailing punctuation (`.`, `,`, `;`, `!`, `?`), while still rejecting partial matches and spoofed suffixes.
5. Changed `written` filter from `facts(t).is_none_or(|f| f.risk.changes_state())` to `facts(t).is_some_and(|f| f.risk.changes_state())` so non-state-changing kernel record tools (`task_plan`, `work_status`, `show`, `task_complete`) no longer blacklist app-returned URLs.

## Reason
Legitimate `web_fetch` calls on URLs returned by `research_web`, emails, JSON connector payloads, markdown links, or earlier turns of the same conversation were being falsely classified as model-fabricated URLs and denied.
