# The connector catalog

One manifest per connector that ships in Magnus (connectors spec, "Catalog
and connector manifests"). They are compiled into the server, so each
release's signature covers them; a separate signed catalog service replaces
that when Alpha Vector's catalog key and signing service exist.

A manifest names the connector's server, how people sign in to it, the
access it asks for, and the class of every tool it has: that class counts as
the organisation owner's classification (owner's ruling 5). A tool the
server lists that its manifest does not name stays hidden until a new
manifest version classifies it.

`registration` is how Magnus is known to the provider:

- `dcr`: Magnus registers itself with the provider's server (nothing to set up).
- `preregistered`: Alpha Vector's own client with that provider; its client
  ID and secret are the organisation's registration for `provider`, set
  once by the owner (Settings, Connectors), kept in the vault. The connector
  is in no one's Library until it is set.
- `cimd`: this server's client ID metadata document is the client ID (no
  catalog connector uses it now).

A preregistered provider's client ID may be absent from
`registrations.toml`: then only the ID the release provisions is used
(Asana's, Shopify's), and the connector cannot be connected until it is.

A brokered connector names the hosts its microVM may reach, or, per store,
`store_domain`: each connection's store is named at sign-in, signed in to
at the store, and is the one host that person's microVM reaches
(`shopify.toml`; decisions/2026-11-29-shopify-brokered.md).

A remote connector whose tools ship a view (MCP Apps) may list, in
`[view]`, the outside addresses its views may use at most: `resource`
(scripts, styles, fonts, pictures), `connect` and `frame`, each
`https://host` or `https://*.domain` (`connect` may also be `wss://`). A
view's frame allows only those of the addresses the view itself asks for;
with no `[view]` it loads nothing from elsewhere
(decisions/2026-12-05-connector-views-draw-under-their-own-policy.md).

Classes: `read`, `reversible_write`, `irreversible`, `financial`, and
`prohibited` (listed by the server, never offered to Magnus and refused
if called: the policy's hard deny).

A connector is withdrawn between releases through `withdrawn.json`: raise
its `serial` with every change and name each withdrawn connector's `id`,
optionally the manifest `versions` withdrawn (a semver requirement) and the
`reason` people are told. The release workflow signs and publishes it
(`release/publish-withdrawals.sh`); the server turns the connector off,
revokes every connection to it and tells each person who had one
(decisions/2026-11-13-catalog-withdrawal.md).
