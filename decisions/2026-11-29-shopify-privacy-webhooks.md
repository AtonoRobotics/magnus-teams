# Shopify's privacy webhooks

Date: 2026-11-29

## Choice

Each server answers Shopify's three mandatory compliance topics at
`<public_url>/v1/connections/store-privacy` (`connectors/store_privacy.rs`):

- **Signed or refused.** A request is acted on only when its
  `X-Shopify-Hmac-Sha256` is the base64 HMAC-SHA256 of the body made with
  the secret of a per-store app set up on this server. It is compared in
  constant time. Anything else gets 401, which is the answer Shopify's
  review checks for. The path is reachable through the tunnel without a
  paired device, like Slack's events, because the signature is the check.
- **`customers/data_request` and `customers/redact`.** Magnus keeps nothing
  about a store's customers. Its tools ask for no customer, and its
  analytics drop columns that name one
  (decisions/2026-11-29-shopify-brokered.md). Each request gets 200 and one
  audit entry, `store_privacy_request`, naming the store, the topic and
  Shopify's request ID. The entry holds nothing of the customer: no ID,
  email or phone. The audit is how the owner can show a store that the
  request was answered.
- **`shop/redact`.** Shopify sends it 48 hours after a store removes the
  app. It ends every sign-in to that store on this server: the token is
  deleted, the microVM is stopped, and each person's Library shows the app
  as not connected (`AppDisconnected`, actor `kernel:store-privacy`).
  Sign-ins to other stores stand. A repeat ends nothing and is still
  answered.
- **Another topic** gets 200 and is ignored.
- **Errors.** A failure inside gets 500, so Shopify sends the request
  again.

## Why

Shopify requires these webhooks for an app in its App Store. The owner's
direction is no ceremony, so there is no queue, export or customer search:
Magnus has no customer data to export or erase, and the audit entry is the
record. Ending the sign-ins is the one thing a removed store still has
here.

## Limits

Shopify takes one compliance address per app. Alpha Vector's Shopify app
therefore names one server's address, teams.pyrallon.ai today. Another
server with its own public address needs its own Shopify app, or a relay
of these webhooks, before it connects stores from Public distribution.

## Owner step

In the Partner dashboard (the app behind `SHOPIFY_CLIENT_ID`), under
Configuration, Compliance webhooks, set all three topics
(`customers/data_request`, `customers/redact`, `shop/redact`) to
`https://teams.pyrallon.ai/v1/connections/store-privacy`. In an app
configuration file, the same is
`[[webhooks.subscriptions]] compliance_topics = [...]` with that `uri`.
This is needed for Public distribution and harmless for Custom.
