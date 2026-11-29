# 2026-11-29 — Client ID metadata documents are built; Shopify stays held, because it takes only documents on its own list

> Superseded for Shopify by 2026-11-29-shopify-brokered.md: the held manifest is removed and Shopify ships brokered. Client ID metadata documents stay, as a general way to sign in.

Supersedes the Shopify half of 2026-11-10-asana-and-shopify.md (its plan:
build client ID metadata documents, publish one, then ship Shopify).

## Choice

**The document.** Each server with a public address (`[server] public_url`,
typed config) serves its own client ID metadata document
(draft-ietf-oauth-client-id-metadata-document; MCP authorization 2026-07-28,
"Client ID Metadata Documents") at `GET /v1/connections/client-metadata.json`,
to anyone, with no session and no device certificate. On the production
server it would read:

```json
{
  "client_id": "https://teams.pyrallon.ai/v1/connections/client-metadata.json",
  "client_name": "Magnus",
  "client_uri": "https://teams.pyrallon.ai",
  "redirect_uris": ["https://teams.pyrallon.ai/v1/connections/callback"],
  "grant_types": ["authorization_code", "refresh_token"],
  "response_types": ["code"],
  "token_endpoint_auth_method": "none"
}
```

`client_id` is exactly the document's own address. It is served as JSON with
`Cache-Control: public, max-age=3600` (`DOCUMENT_CACHE_SECS`). A server with
no public address serves none and has no client ID.

**The sign-in.** A manifest with `registration = "cimd"` makes a connector
with `cimd = true`. Its sign-in is the third way beside a preregistered
client and dynamic registration (`connector_sign_in`). The client ID is the
document's address, PKCE (S256) is always sent, and no secret is sent or
kept. The sign-in is refused, with the reason, on a server with no public
address, and when the provider's metadata does not say
`client_id_metadata_document_supported: true`. With no public address the
connector is not ready (`provider_ready`), and its card says so the same way
as an unprovisioned client's: "can't be connected on this server yet".

**The redirect.** The document names one redirect, the server's own
`<public_url>/v1/connections/callback`. The provider sends the browser
there. The callback finds the sign-in waiting for that `state` and sends the
browser on, with only the answer (`code`, `state`, `iss`, `error`,
`error_description`), to the address the sign-in was started from: the
desktop's loopback address, or the server's own `/connected` page when it was
started in a browser. The person's own session finishes it there, as every
other sign-in is finished. An unknown or finished `state` gets an empty 404.
The token exchange repeats the callback as `redirect_uri`. The desktop and
the web app need no change: they start the sign-in with their own address,
as they do for an app that registers Magnus itself.

## Reason

- An https redirect on the server's own address is the one a provider is
  likeliest to accept, and the only one the server can name for both the
  desktop and the browser. The desktop picks any free port, and the
  provider never sees it.
- The callback hands the answer on and does not finish the sign-in itself.
  The browser that reaches it carries no Magnus session: the desktop opens
  the system browser. A callback that finished a sign-in by `state` alone
  would let someone start a sign-in, send the address to another person,
  and receive that person's store in their own Magnus. Finishing in the
  starter's session, which `SignIns::take` checks, rules that out, as for
  Slack's https callback (`/oauth/slack/callback`), which works the same way.
- `token_endpoint_auth_method: "none"` and no secret: the document is
  public, and the draft forbids shared-secret methods for it.
- The two paths are exempt from the device-certificate check
  (`devices::admit`), as Slack's callback is: Shopify's fetcher and the
  person's system browser hold no device certificate.

## What the probes showed (2026-11-29, read only, from magnus-server)

- `https://setup.shopify.com/.well-known/oauth-protected-resource`: resource
  `https://setup.shopify.com/mcp`, authorization server
  `https://setup.shopify.com/auth`, 37 scopes, the same list as on 2026-11-10.
- `https://setup.shopify.com/.well-known/oauth-authorization-server/auth`:
  authorize `https://setup.shopify.com/oauth/authorize`, token
  `/oauth/token`, revoke `/oauth/revoke`, no registration endpoint,
  `client_id_metadata_document_supported: true`, PKCE S256 only, token and
  revocation auth `none`. No `authorization_response_iss_parameter_supported`.
- The authorize endpoint, with PKCE and `resource=https://setup.shopify.com/mcp`:
  - a plain client ID with a loopback redirect: 400 `invalid_request`,
    "redirect_uri is not registered for this client_id";
  - Claude's document (`https://claude.ai/oauth/mcp-oauth-client-metadata`)
    with its own redirect: 302 to Shopify's consent page. With any other
    redirect, loopback included: 400 `invalid_request`. Listed documents are
    held to their redirects;
  - VS Code's published, valid document
    (`https://vscode.dev/oauth/client-metadata.json`) with either of the
    redirects it names: 400 `unauthorized_client`;
  - `https://teams.pyrallon.ai/v1/connections/client-metadata.json` with its
    callback: 400 `unauthorized_client`. The same answer came while the
    production address answered 502 to everything, so the answer did not
    depend on the document;
  - `https://httpbin.org/delay/8` as the client ID: `unauthorized_client`
    in 0.19 s. A fetch of that address takes 8 s, so Shopify refused it
    without fetching it;
  - a malformed client ID (no path, or a query) or an unresolvable host:
    `invalid_client`.
- Shopify therefore takes only the client IDs on its own list, and refuses
  every other document before it fetches it, whatever the document says.
  Publishing Magnus's document does not change that. The 2026-11-10
  decision's next step, "check that Shopify accepts a loopback redirect named
  in it", cannot be taken: Shopify never reads the document.
- The tools setup.shopify.com/mcp lists with no sign-in have changed since
  2026-11-10: 36 now, with theme, file and new-store tools added, and
  `search_products`, `get-collection`, `get-product`, the order and customer
  tools, `create-product` and `update-product` gone. A signed-in list may
  differ. The manifest's classes stay as written and are read again, signed
  in, before it ships.

## Shopify stays held

`catalog/shopify.toml` stays in `HELD`. Shipping it would put a card in every
Library that fails on every click. The cimd flow is generic and stays: any
provider that takes documents from clients it does not know can be
catalogued with `registration = "cimd"`. The manifest's default scopes now
carry every read the store context needs, with no step after the sign-in.
The shop (`get-shop-info`) needs no scope. Products and collections need
`write_products`, because Shopify's list offers no `read_products`. Sales
(`run-analytics-query`) run ShopifyQL, whose `shopifyqlQuery` requires
`read_reports` (Shopify's Admin GraphQL reference), which was missing and is
added, with its plain line. `audience` and `label` are unchanged.

## Owner steps

1. Ask Shopify to allowlist Magnus's client ID,
   `https://teams.pyrallon.ai/v1/connections/client-metadata.json`, with its
   redirect `https://teams.pyrallon.ai/v1/connections/callback`, for
   setup.shopify.com's MCP sign-in (Shopify's partner or developer support).
   Until then nothing Magnus publishes is read.
2. Once a release with this change is live, check that Shopify's fetcher
   reaches the document through Cloudflare with no challenge page:

   ```sh
   curl -sS -D - -A 'Shopify-Fetcher-Check' https://teams.pyrallon.ai/v1/connections/client-metadata.json
   ```

   It must answer `200`, `content-type: application/json`, and the JSON
   above, not an HTML page. An answer with `cf-mitigated: challenge`, a 403
   or HTML means a WAF, Bot Fight or client-certificate rule stands in the
   way. Exempt `/v1/connections/client-metadata.json` and
   `/v1/connections/callback` there, as for Slack's paths. Also run
   `curl -sS -o /dev/null -w '%{http_code}\n' 'https://teams.pyrallon.ai/v1/connections/callback?state=x'`,
   which must answer `404` from Magnus, not a challenge.
3. When Shopify lists the client: sign in once to read the tool list signed
   in, class any changed tool, and move `shopify.toml` from `HELD` into
   `SOURCES`.
