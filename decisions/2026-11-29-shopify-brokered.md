# 2026-11-29 — Shopify ships brokered over each store's own Admin API

Supersedes the Shopify half of 2026-11-10-asana-and-shopify.md and the
Shopify part of 2026-11-29-shopify-client-metadata.md. The held manifest of
Shopify's own server (setup.shopify.com/mcp) and its `HELD` entry in
`catalog.rs` are removed.

## Choice

**Why brokered.** Shopify's own server signs in only client ID metadata
documents on Shopify's own list, and Magnus's is not on it (probed
2026-11-29), so a store owner cannot connect it today. Magnus needs a
company's store for its context at onboarding: the shop's name, what it
sells and how its sales go. The 2026-11-10 decision rejected a brokered
Admin API connector only because a manifest's exact host list cannot name
per-store hosts. That is solved below, so `catalog/shopify.toml` is now a
brokered connector (`brokered/shopify`) over the store's Admin GraphQL API,
version 2026-10, and a store owner can connect it today.

**Sign-in.** Shopify's authorization code grant, at the store itself, with
Alpha Vector's Shopify app (`registration = "preregistered"`, provider
`shopify`, confidential). Its client ID and secret are the repository's
`SHOPIFY_CLIENT_ID` and `SHOPIFY_CLIENT_SECRET`, provisioned into the
vault by the release as Asana's are (`release/provision-registrations.sh`).
The catalog names no client ID.

- The person names their store when they connect (`acme`, or
  `acme.myshopify.com`): the connect flow asks for it first. Signing in
  again goes to the store connected before.
- The browser goes to `https://<store>/admin/oauth/authorize` with the
  client ID, the scopes comma-separated, `state`, and the redirect
  `<public_url>/v1/connections/callback`. No `grant_options[]`, so the
  token is the store's offline token: Magnus works when no one is signed
  in to Shopify.
- The store sends the browser back to the callback. The callback checks
  Shopify's `hmac` before anything else: the hex HMAC-SHA256, made with the
  app's secret, of every other field sorted and joined as `key=value` with
  `&` (checked over the fields as sent and as decoded, with a constant-time
  compare). It also checks that `shop` is the store the sign-in went to. A
  signed answer from that store is handed on, as every callback answer is,
  to where the sign-in started (the desktop's loopback address or the
  server's `/connected` page). Anything else is handed on as
  `access_denied`, with no code. The person's own session then finishes it,
  and only an answer the callback marked signed can be finished.
- The code is exchanged at `https://<store>/admin/oauth/access_token` with
  the client ID, the secret and `expiring=1`. Shopify requires expiring
  offline tokens of new apps, and the existing refresh path renews them
  (`grant_type=refresh_token` with the secret at the same endpoint). The
  store is kept with the tokens (`Tokens.store`), and the card shows it as
  the account.

**Scopes, by default and least.** `read_products` covers products,
collections and variants. `read_orders` covers orders from the last 60
days. `read_reports` covers ShopifyQL (`shopifyqlQuery`, per Shopify's
Admin GraphQL reference). `read_inventory` covers stock. The shop itself
needs none. No tool writes, so no write scope is asked for. `read_all_orders`
(older orders) and protected customer data are not asked for: Shopify
approves each per app, and Magnus reads no customer.

**Per-store host.** A manifest names `store_domain = "myshopify.com"` in
place of `hosts` and `issuer` (`catalog::kind_problem`). The connector's
microVM is launched with its proxy admitting the manifest's hosts (none
here) and the one store the person's sign-in is for
(`brokered::hosts_for`). The store comes from the kept sign-in, never from
the model or the call's input, and it is checked again at each call as one
label directly under the domain: `^[a-z0-9-]+\.myshopify\.com$`, at most
63 characters, no leading or trailing hyphen, no port, path or deeper name
(`brokered::store_host`). The server passes the store to the image in
`_meta["io.magnus/host"]`, and the image refuses any host that is not a
store's. An instance whose admitted hosts differ from the call's (the
person connected another store) is stopped and a new one started.

Why this is safe:

1. Every name directly under myshopify.com is a Shopify store, served by
   Shopify. The proxy still dials only public addresses, so a name pointed
   inside the server's network reaches nothing there.
2. The host comes from the person's own completed sign-in: a store that
   Shopify authorised and signed an answer for, with that store's own
   token. Typing someone else's store gets nowhere without signing in as
   its staff.
3. Each instance admits exactly one store: never a wildcard, never another
   store, never admin.shopify.com.
4. The token only ever goes to the store that issued it, over TLS checked
   for that store's name inside the microVM.

**Tools.** Each tool is classed `read`, and the label is
`private+untrusted`. The tools discovery already calls keep their names.

| Tool | Reads |
| --- | --- |
| `get-shop-info` | Name, domain, currency, country, plan |
| `search_products` | Title, type, vendor, price range, status, stock |
| `get-product` | One product: variants (price, SKU, stock), collections |
| `search_collections` | Collections with how many products each has |
| `get-inventory-levels` | Stock by variant, or what is below a level |
| `list-orders` | Newest orders, or an order search |
| `get-order` | One order's totals and what was bought |
| `orders-summary` | The last N days (at most 60) in totals: count, total, average, by status and by day |
| `run-analytics-query` | ShopifyQL totals and trends |

No order tool asks for or answers a customer, address, email or phone.
`run-analytics-query` refuses a query that names a person and leaves out
any column about one. The sales read is totals and trends, never customer
names.

**Not revoked from here.** Shopify gives an app no OAuth revocation.
Disconnect deletes the token, and the person is pointed to the store's
Apps settings (`remove_access`) to remove the app.

**Client ID metadata documents stay.** They are a general MCP way to sign
in. No catalog connector uses them now, and a server that takes them signs
in with no setup. Only their Shopify use is superseded.

## Owner steps (Shopify Partner dashboard, the app behind `SHOPIFY_CLIENT_ID`)

1. **Redirect.** Under Configuration, App URL and Allowed redirection
   URL(s), add exactly `https://teams.pyrallon.ai/v1/connections/callback`.
2. **Scopes.** Set the access scopes to `read_products`, `read_orders`,
   `read_reports` and `read_inventory`. The sign-in asks for exactly these.
3. **Token type.** Leave expiring offline tokens on (Shopify's default for
   new apps). Magnus refreshes them.
4. **Distribution.** Choose how stores install it:
   - Recommended for now: **Custom distribution**, one store per install
     link. No review, and it works today for the company's own store.
   - **Public distribution** (Shopify App Store review) before any other
     company's store connects. Public apps must also answer the mandatory
     privacy webhooks. Magnus does: set their address as in
     decisions/2026-11-29-shopify-privacy-webhooks.md.
5. **Release.** Confirm `SHOPIFY_CLIENT_ID` and `SHOPIFY_CLIENT_SECRET` in
   the repository secrets are this app's. The next release provisions them,
   and the Library card turns ready.
