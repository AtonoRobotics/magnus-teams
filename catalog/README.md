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

A preregistered provider's client ID may be absent from
`registrations.toml`: then only the ID the release provisions is used
(Asana's), and the connector cannot be connected until it is.

A manifest whose provider does not yet let Magnus sign in is held:
written, checked by the catalog's tests (`HELD`), and not shipped.
`shopify.toml` signs in with `cimd`, this server's client ID metadata
document, and is held because Shopify takes only the documents on its own
list (decisions/2026-11-29-shopify-client-metadata.md).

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
