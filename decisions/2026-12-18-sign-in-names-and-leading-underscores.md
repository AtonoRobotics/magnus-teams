# A sign-in to an app ending in `_` is its owner's

Erasing a person revoked their sign-ins by reading each vault name back (`AccountRef::of_name`). It split `connector_<app>__<key>` at the first `__`, so Bob's sign-in to an app named `notes_` (`connector_notes___bob`) was read as app `notes` and person `_bob`. Erasing Bob left it in the vault and never revoked it at the app. `person_erasure.rs` tests exactly this, but had not run since 2026-11-23 (see below), so the gap went unseen.

Choice: an app's name holds no `__` but may end in `_`. The `__` before the key is therefore the last two of the first run of underscores. A person id may no longer start with `_` (`valid_person_id`), or `_bob` could not be told from Bob. Production had no such id and no such sign-in when this changed (2026-12-18).

The person-erasure suite fixes:
- Since the one account rule (2026-11-23), the console names itself `console`: an `admin:<id>` actor must be a real admin. The tests used `admin:root`, as `brokered.rs` did.
- The fixture person `ops__bob` broke the no-`__` id rule; it is `ops_bob` now, still ending the way Bob's sign-ins do.
