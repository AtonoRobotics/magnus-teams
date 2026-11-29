# Disconnect removes Magnus from a Shopify store

Date: 2026-11-29

## Choice

Shopify has no OAuth revocation. Disconnect ends a store sign-in at the
store by removing the app from it: `DELETE
/admin/api_permissions/current.json` with the sign-in's token
(`connectors/store.rs`, `uninstall`). This makes every token to that store
stop working. Two days later Shopify sends `shop/redact`, which ends
whatever is left (decisions/2026-11-29-shopify-privacy-webhooks.md).

- **The last one removes it.** The app is installed once per store, so
  removing it ends every sign-in to that store, not only the person's own.
  While others on this server are still connected to the store, Disconnect
  ends the person's sign-in here only. The app stays installed, and the
  answer says `kept_for_others`. The desktop says Magnus stays in the store
  for the others and does not send the person to remove it there. The last
  person to disconnect from the store removes it.
- **A fresh token.** Shopify's tokens expire after an hour. Disconnect
  refreshes a store's token before the sign-in starts ending, so the
  removal does not fail on a stale token.
- **Refused.** If the store refuses the token (401), or cannot be reached,
  the sign-in still ends here. The answer says the app was not removed, and
  the person is pointed to the store's Apps settings (`remove_access`), as
  for any app that cannot end a sign-in itself.
- **Everywhere a sign-in ends.** The same removal runs when an app is
  withdrawn from the catalog and when a person is erased, since both end
  sign-ins through `revoke`.

## Why

Disconnect promises that the sign-in is ended at the app where the app
allows it (connectors spec, Lifecycle). For Shopify, removing the app is
the only way. Removing it while a colleague still depends on it would
silently break their connection, which is worse than leaving it installed
until the last of them leaves.
