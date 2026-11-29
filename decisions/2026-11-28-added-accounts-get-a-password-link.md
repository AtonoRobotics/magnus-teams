# An added account always gets a link to choose its password

People an admin added could not sign in. Their account waits, invited, for a first password, but every way they reached for one went wrong:

- "Forgot password?" sent an invited account nothing, because only active accounts got recovery links.
- A workspace or admin sign-up link (`/join`, `/invite?link=`) asked them to make an account, then refused their address as taken and said "sign in instead". They could not sign in without a password.
- A workspace invite by their address added them silently and emailed nothing, and the app said "The workspace is in their app now".

The choice: `passwords::email_password_link` is the one way to email someone a link to choose their password. An active account gets its one-hour recovery link. An invited account gets a fresh invitation, which opens `/invite?token=`, the page that asks only for a password. It sends nothing more within `RESET_RESEND_SECONDS` of the last invitation, so a stranger typing the address cannot flood the person or keep killing the link they were just sent. "Forgot password?" and the sign-up forms (for an address that already has an account) both call it. A workspace invite to someone still invited adds them and emails their invitation from the inviter, as it does for someone new, and the app says so.

Why: the link to an existing account's owner goes to their own address, the same proof "Forgot password?" relies on. No sign-up form ever makes a second account for an address. No new promise is made about anyone's data.
