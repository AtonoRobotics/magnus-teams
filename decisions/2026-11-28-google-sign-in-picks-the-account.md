# A Google sign-in lets the person pick the account

Like Microsoft's (2026-11-28-microsoft-sign-in-picks-the-account.md), a
Google sign-in went straight to the account the browser had when only one
was signed in there. Someone signed in to their personal Gmail could not
connect their work Workspace account without signing out first.

Google sign-ins now send `prompt=select_account consent`. Google takes
several prompts separated by spaces: it shows the account picker, with
"Use another account", then the consent screen. `consent` stays because
with `access_type=offline` it is what makes Google give a refresh token
that lasts.
