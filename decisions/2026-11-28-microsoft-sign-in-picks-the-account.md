# A Microsoft sign-in lets the person pick the account

Connecting Outlook, Outlook Calendar or OneDrive offered no choice of
account. Someone with a work (Microsoft 365) and a personal (Outlook.com)
account was signed in silently with whichever one the browser already had.

The registration and the catalog were already right: the authority is
`common`, which takes both work and personal accounts. The authorize
request sent no `prompt`, and without one Microsoft reuses the browser's
session.

Every sign-in whose authorize endpoint is on `login.microsoftonline.com`
now sends `prompt=select_account`, so Microsoft shows its account picker,
with "Use another account" to add one. `select_account` and not `login` or
`consent`: the person picks, but is not made to type a password or approve
again for an account they already use.

The relayed sign-in built its own copy of the authorize address and would
have missed this. It now uses the one builder (`authorize_url`), so a
provider's extra parameters are set in one place.
