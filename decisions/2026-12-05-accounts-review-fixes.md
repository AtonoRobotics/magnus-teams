# Accounts after `AccountRef`: a review's fixes

2026-12-05. A review of the one-account work (2026-12-04,
`one-account-for-every-sign-in.md`) found these.

## What was wrong, and the choice

- **A person id with `__` reached another person's accounts.** A sign-in's
  key is the owner's id, `__` and the slot. A shared project's owner
  inviting `alice__x@…` made a person `alice__x`, and a relayed sign-in of
  theirs was read back from its key as alice's slot `x`: the token was kept
  as `connector_<app>__alice__x` and alice's Magnus could use a mailbox
  someone else controls. Now no person id holds `__`:
  `accounts::valid_person_id` refuses it (the directory, invitations and
  the config's `[[people]]` all check it), and an address's local part
  gives one underscore for a run of them (`alice__x@` gives `alice_x`). A
  sign-in waiting for its code, here or at the relay, keeps its
  `AccountRef` (owner and slot apart) and never reads one back from a key.
- **Watches stopped for apps no one signs in to.** A poll (and a call's
  answer to a watched read) went through `default_account`, which lists
  only sign-ins, so an app with the organisation's key or no credential had
  none: every poll failed. `Kernel::watch_account` is the account a watch
  reads through: the primary for such an app, as `resolve_account` takes
  it, else the default account when it has not lapsed.
- **Polls started that could not read.** A watch was polled when any
  account was connected and not all had lapsed, but read only through the
  default account: with several and no primary, or a lapsed primary beside
  a working slot, each sweep started a poll that failed. A watch is now
  polled only when `watch_account` gives one.
- **An accepted changed tool was refused through a slot.** Connecting again
  accepts a changed tool for the person (`Change::Consented` keeps their
  id), and the listing offers it by owner, but the boundary checked it
  under the slot's key. It now checks it under the owner's.
- **A slot's refusal did not show.** The app index looked for a refusal to
  list tools under the primary's vault name by hand; it now asks the
  account tools are listed through (`listing_account`) for its name.
- **The autostart entry quoted for one layer of two.** The Desktop Entry
  spec's Exec key undoes string escapes before quoting, so inside quotes a
  literal `"`, `` ` `` or `$` is `\\"`, `` \\` ``, `\\$`, and a backslash
  four of them. It wrote `\"` and `\$`.
- **Token pages shared the sign-in limit, untested.** Invitation accept and
  the recovery page and form counted against the same per-address bucket
  as sign-ins begun, so guessing tokens stopped sign-ins from there. They
  now have their own count (`MAX_TOKEN_PAGE_REQUESTS` per ten minutes).

## Tests

`invitations::an_address_with_two_underscores_gives_no_slot_of_another_person`,
`config::load::a_configured_person_id_with_two_underscores_is_refused`,
`connectors::accounts_tests::{an_app_no_one_signs_in_to_has_its_watched_reads_read,
a_watch_is_polled_only_through_an_account_that_can_answer,
an_accepted_change_is_usable_through_a_slot, the_app_index_says_a_slot_was_refused}`,
`api::sign_in::limit_tests::guessing_tokens_is_held_off_apart_from_sign_ins`,
and the desktop app's autostart entry test.

Push subscriptions still follow the default account only (known).
