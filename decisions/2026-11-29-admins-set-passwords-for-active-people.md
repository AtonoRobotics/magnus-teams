# Admins set a one-time password for active people too

The owner asked for it (2026-11-29). This replaces the rule in `2026-11-29-admins-set-a-one-time-password.md` that an active person's password is changed only by its holder, and the store's refusal of a temporary password for an account in use (#508).

Set password in Admin › People now works on active rows as well as invited ones. It sets the same one-time password, through `Kernel::set_one_time_password` at `/v1/admin/people/{id}/password`, which replaces `/invite/password`. The person signs in with it once and chooses their own.

For someone active, an admin could otherwise get into their account and read their private data. So it is never quiet:
- Their own password stops working at once, and every session of theirs ends.
- They are emailed that an administrator, by name, reset it. The email never carries the password.
- An authenticator they enrolled stays, so its code is still needed at the sign-in after they choose. An admin alone cannot get past it.
- The admin audit records it as `password_set`, with the password redacted, and the log records `PasswordChanged` with `how: "one_time"`.
- The account rule still applies: an admin cannot set an owner's password, and no one's is set while they are turned off.
