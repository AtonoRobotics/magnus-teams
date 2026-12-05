# One account for every sign-in: `AccountRef`

2026-12-04. From an architecture review of the kernel. Since a person can
hold several accounts on one app (2026-11-30, `AccountSlot`), the account a
sign-in is kept for travelled as a string, `mo` or `mo__work`, and each
caller read the vault's names and split that string itself. Several read it
differently.

## What was wrong

- Withdrawing a catalog app ended the wrong account. It went through every
  sign-in to the app, `connector_google__alice__work` included, but read
  only the owner from the name and disconnected `alice`. Alice's `work`
  sign-in was never revoked or deleted, was still counted as ended, and she
  was told it had ended.
- An erased person's named slots came back from older backups.
  `person_stores::owner_of` read `alice__work` as the owner of
  `connector_microsoft__alice__work`, so the backup clean-up never matched
  it and her `work` refresh token stayed in every older backup (Microsoft
  has no revoke). `secret_scope` read the names by hand too.
- Brokered microVMs were kept per `(app, alice__work)`, but erasing a
  person, and halting one, stopped `(any app, alice)` by exact string. Her
  `work` microVM kept running, and the fence that stops a waiting call
  never moved for it.
- Which account a call used was decided in several places, and one of them
  fell back without saying so. With no primary signed in, every lookup took
  the first named slot. A routine kept to `["google:primary"]` resolved to
  the person, and the token lookup then fell back to `alice__client`: it
  acted through an account it was kept from. More access an app asked for on
  a `work` call was asked of the primary's sign-in. The tool list was read
  through the primary, so a primary the app refused hid a working slot's
  tools. Disconnecting `work` tore down the primary's push subscriptions.
- A second Shopify store is given a slot named from its label, which may
  be 63 characters, but a slot could be only 48. A longer label gave no
  slot, and the second store replaced the primary's.
- Removing an app (`revoke_all`) revoked each sign-in at the provider
  without the check Disconnect makes, so it also cut off a sibling app that
  signed in with the same grant.

## The choice

`connectors::AccountRef { owner, slot }` is the account a sign-in is kept
for. The sign-in store is the only place that makes a vault name from one
(`AccountRef::name`, `key`) or reads one back (`AccountRef::of_name`,
`of_key`). It reads only a name exactly as it writes it.
`SignInStore::sign_ins(vault, app, owner)` is the one listing: every
sign-in, to one app or all, of one owner or anyone, each with its whole
account.

Which account a call acts through is decided once, by
`Kernel::resolve_account`: the slot the call names (`account_slot`); or the
one slot a routine is kept to; or the owner's `default_account`, which is
the primary, or the only account there is. When there are several accounts
and no primary, no account is chosen, and the call is refused with the
names of the accounts. A routine's `allowed_accounts` is checked against
the account chosen. The token lookup (`connector_secret`), the brokered
call, the fence, more access asked for, Disconnect and a draft's account
label take that `AccountRef` and use that account only.

- A brokered microVM is keyed by its account. `Brokered::stop` takes
  `Whose`: everyone, every account of one owner (erasure, a person's halt),
  or one account (Disconnect). The fence counts all three.
- The tools are listed through the first account the app still accepts
  (`listing_account`). An app counts as lapsed only when it refused every
  account.
- Push subscriptions and watched reads go through the default account. A
  Disconnect tears down the push subscriptions only when it ends that
  account. A call through another account does not feed the watches.
- `AccountSlot` may be as long as a store's label (`STORE_LABEL_MAX`, 63).
  A store that still gets no slot is refused, and the primary's store is
  left as it is.
- `revoke_all` keeps a grant another of the owner's apps still uses at the
  provider, the same way `disconnect` does (`shares_grant`).

Removed: `slot_owner`, `split_slot`, `SignInOwner::parse_slot`,
`SignInOwner::of_name`, `Kernel::owner_slots`, `effective_slot_owner` and
`action_app_owner`, and the hand parsing in `person_stores::owner_of` and
`secret_scope`. They are listed in `ci/retired.txt`.

## Left open

- Push subscriptions and watches are per person. Only the default account
  is subscribed and polled, so a second mailbox wakes nothing yet. Per-slot
  subscriptions need the push events and routes keyed by account. That
  work is larger and is not done here.
- A person id may contain `__` (`accounts::valid_person_id`). A person
  named `alice__work` would read as `alice`'s `work` slot. No such ids
  exist, and admins name people. Forbidding `__` in new ids is a separate
  change.
- A sign-in waiting for its code still carries the account as its key
  string (`Pending.person`, the relay's handoff), and is read back with
  `AccountRef::of_key`.

## Tests

- `connectors/sign_in_store_tests.rs`: names read back into accounts
  exactly; the one listing; a 63-character store label names a slot.
- `catalog_withdrawal_tests.rs`: a withdrawn app's `work` slot is revoked
  and deleted as well as the primary, and the person is told once.
- `person_stores_tests.rs`: an erasure reaches a person's slotted sign-ins
  in older backups, and no project's or other person's.
- `brokered_tests.rs`: a person's stop fences every account of theirs; one
  slot's Disconnect fences only that slot.
- `connectors/accounts_tests.rs`: a routine kept to the primary sends
  nothing through another account; with no primary, a call goes through
  the only account, and with several it goes through none until it names
  one; more access is asked of the account the call went through; a refused
  primary hides no working slot's tools; disconnecting a slot leaves the
  primary's push subscriptions.
- `connectors/standing_tests.rs`: removing an app keeps a grant its
  sibling still uses.
