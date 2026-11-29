# The last appliance readers are removed

Steps 3 and 4 of `docs/proposals/2026-11-28-appliance-to-server.md`, the
same day as the rename.

## Choice

- The owner had the harness patch applied
  (`docs/proposals/applied/2026-11-28-harness-server.patch`): the test
  server is `TestServer` in `tests/invariants/src/server.rs`, its binary
  `magnus-test-server`, and `tests/scratch` uses those names.
- Production's `magnus.toml` says `[server]` (renamed with the owner's go-ahead
  on 2026-11-28), so the config's `appliance` alias and the three scripts'
  fallback to it are deleted.
- `computerd` is reinstalled with `<updates>/server/`, so `publish.sh` no
  longer moves `appliance/` or makes the link, and the link is deleted on
  production.
- `progress/` says server too: the harness's file and binary by their new
  names, and the paths that were magnus-claude's are said as magnus-claude's.
- What keeps the word: the desktop store's `appliance` alias, for good,
  because each person's app file is never rewritten for them.
