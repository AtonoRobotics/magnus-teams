# Connectors' views draw on a site of their own

## Choice
A server can name a view site in its config, `[server] view_origin`: a
domain registered apart from the server's own, such as
`https://*.magnusviews.example`. With one, a connector's view is drawn there
instead of in an opaque sandbox: it has a real origin, so it keeps storage
(cookies of its own, `localStorage`, IndexedDB) as it does in Claude, whose
views draw on a domain of their own. Without one, nothing changes
(`2026-12-05-connector-views-draw-under-their-own-policy.md`).

- **A site apart.** Magnus's session cookie is host-only and
  `SameSite=Strict`. A subdomain of the server's own domain is the same site,
  so a browser would send that cookie with a view's requests to the server.
  The view site must therefore be a different registered domain. The server
  refuses to start with a view site on its own site (its last two labels; at
  worst this refuses a safe one) or with no `public_url` (`view_origin`).
- **A host per connector.** With `https://*.domain`, each connector's views
  are drawn on a host of their own, the first 16 hex digits of the SHA-256 of
  its name under the domain. One app's view reaches no other app's storage.
  `https://domain` puts every view on one host. Use it only if a wildcard
  certificate is not to be had.
- **What the view host serves.** Only the one-time page of a view held for
  that very host (`GET /v1/ui/frames/{id}`), checked before anything else
  the server runs (`ui::view_host`). It serves no app, API or sign-in. A page
  held for one host is not served on another, nor on the server's own
  address, and a server page is not served on a view host. Like the server's
  own frame pages, it needs no sign-in or paired device. Its address is
  long, works once and stops after a minute. So the device-certificate check
  is not asked of it, and the view site's Cloudflare zone has no
  client-certificate rule.
- **Its headers.** The view's own policy (`view_policy`), plus
  `sandbox allow-scripts allow-same-origin` and `frame-ancestors` naming the
  Magnus pages that may frame it: the server's public address, the address
  the asking page reached the server by (such as a LAN address, reduced to
  a plain https origin), and the desktop app's own pages. Also no-store,
  `Referrer-Policy: no-referrer` and nosniff.
- **The chat's side.** The frame gets `allow-same-origin` only when the
  server says the page has an origin of its own and that origin is not the
  chat's. The chat writes to the view at its origin only and hears it only
  from that origin and that frame. The server's page lets itself frame
  exactly the view hosts (`frame-src … https://*.domain`). The app's static
  policies (`index.html`, `tauri.conf.json`) allow `https:` frames, since
  the view site is set per server and not known when the app is built. In a
  browser the header's exact list still applies, because both policies
  must allow a frame. In the desktop app, the frames the app makes are the
  view pages and its own `magnus-frame:` pages, each sandboxed under its own
  policy. The desktop app asks the server for the page first and serves it
  itself only when the server has no view site.

## Reason
The person asked for the separate frame domain the earlier decision named
as the next step, so views keep storage as they do in Claude. This is the
same shape Claude uses: a separate registered domain, a host per app, and
pages that only the host may frame. Isolation still comes from the browser
treating the view site as a different site, not from the sandbox alone.

Registering the domain, its Cloudflare zone, the wildcard DNS record and
the tunnel's ingress for it are steps on the production host and in the
account, so they are the owner's
(`docs/remote-access-and-relay.md`, "A site for connectors' views").
Until the config names a view site, views draw in the opaque sandbox as
before.
