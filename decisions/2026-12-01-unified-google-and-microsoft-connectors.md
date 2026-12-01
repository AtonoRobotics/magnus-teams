# Unified Google and Microsoft 365 connectors and full Magnus feature coverage

## Choices

1. **Unified `google` connector (`brokered/google-workspace`, `catalog/google.toml`)**:
   - Replaced the four separate Google brokered connectors (`google-gmail`, `google-calendar`, `google-drive`, `google-chat`) with one brokered microVM server (`magnus-google-workspace`) and one OAuth sign-in (`google`).
   - Prefixed tools by service (`gmail_*`, `calendar_*`, `drive_*`, `docs_*`, `sheets_*`, `slides_*`, `tasks_*`, `forms_*`, `chat_*`) to avoid name collisions and widen Drive/Docs/Sheets/Slides access to full edit scopes (`drive`, `documents`, `spreadsheets`, `presentations`) plus Google Tasks (`tasks`) and Google Forms (`forms.body.readonly`, `forms.responses.readonly`).
   - Fixed the Drive `[[watch]]` key from `id` to `id+modified_time` so edits to existing files wake Magnus, and wired all four Google watches (`gmail_search_threads`, `calendar_list_events`, `drive_list_recent_files`, `chat_search_conversations`) plus automatic Calendar and Drive push subscriptions on the single `google` app.

2. **Unified `microsoft` connector (`brokered/microsoft-365`, `catalog/microsoft.toml`)**:
   - Replaced the three separate Microsoft brokered connectors (`microsoft-outlook`, `microsoft-calendar`, `microsoft-onedrive`) with one brokered microVM server (`magnus-microsoft-365`) and one OAuth sign-in (`microsoft`) over `graph.microsoft.com`.
   - Added missing parity tools using already-granted Graph scopes: Outlook `outlook_get_attachment`, `outlook_forward_draft`, `outlook_delete_draft`, `outlook_list_folders`, `outlook_create_folder`, `outlook_mark_read`; Calendar `calendar_search_events`, `calendar_suggest_time`, `calendar_delete_event`; OneDrive `onedrive_get_file_metadata`, `onedrive_create_folder`; and Excel Workbook `excel_list_worksheets`, `excel_read_values`, `excel_update_values`, `excel_append_rows`.
   - Added `[sent]` recipient provenance (`outlook_search_messages`), `[read_back.calendar_create_event]`, and automatic mail/calendar/drive Graph push subscriptions on the single `microsoft` app.

3. **Kernel multi-channel push subscriptions, prefix-aware staging, and per-app unsubscribe**:
   - Added an optional `channel` field to `push::Change` (`Subscribed`, `Renewed`, `Unsubscribed`, `SubscribeFailed`) with `#[serde(default)]` for full replay compatibility, allowing a single connector (`google` or `microsoft`) to hold and tear down multiple provider webhook subscriptions.
   - Updated `staging::classify_stageable` to classify mail, calendar, and chat sends by tool prefix (`gmail_*`, `outlook_*`, `calendar_*`, `chat_*`), and updated `unsubscribe` to map each mail app (`google`, `microsoft`) to its prefixed message-read tool (`gmail_get_message`, `outlook_get_message`).

4. **Full Magnus feature coverage across remaining connectors**:
   - Added brokered tool parity to `slack` (`update_message`, `delete_message`, `list_users`, `get_profile`), `xero` and `quickbooks` (`list_accounts`, `list_bills`, `list_payments`, `get_balance_sheet`), `stripe` (`get_customer`, `list_disputes`, `list_refunds`, `list_payouts`), and `shopify` (`get-draft-order`).
   - Added proactive `[[watch]]` reads to `shopify`, `stripe`, `xero`, `linear`, `notion`, `sentry`, and `gitlab`; added `[read_back]` to `shopify`, `stripe`, `xero`, and `quickbooks`; reclassified reversible creates/updates on `linear` and `notion` to `reversible_write` so they stage asynchronously; added finance/commerce stated reads to `onboarding::sources::PROFILE_TOOLS`; wired `xero`, `quickbooks`, `stripe`, and `shopify` into `catalog/routines/*.toml`; and removed the unused `[sentry]` entry from `catalog/registrations.toml`.

## Reason

Users expect one Google sign-in and one Microsoft 365 sign-in rather than managing separate cards, duplicate OAuth grants, and multiple microVMs per suite. Wiring watches, push subscriptions, sent provenance, read-back, async staging, attachments, onboarding profile reads, and routines across every connector ensures Magnus can use every platform capability consistently across all connected systems.
