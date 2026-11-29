# The config section is `[server]`

First step of the appliance-to-server plan
(`docs/proposals/2026-11-28-appliance-to-server.md`).

## Choice

- `magnus.toml`'s section is read as `[server]`, and still as `[appliance]`
  for every config already written. A config with both is refused at startup
  as a duplicate, so neither silently wins. The owner can rename
  production's section once this release runs there.
- `install-voice.sh` and `install-whisper.sh` default to
  `$HOME/.magnus-teams/voice` and `…/whisper`. They defaulted to
  `~/.magnus-appliance/`, which is magnus-claude's folder on this host.
- The plan had a transition release reading `server/` and `appliance/` for
  releases, and the page accepting either name from its shell. Neither is
  needed. Package names already come from each manifest's `file`. The first
  `publish.sh` that writes `server/` moves `appliance/` there and leaves
  `appliance` as a link, which the older server and `computerd` (its folder
  baked into `/etc/magnus/computerd-update.toml`) read through. The page is
  bundled with its shell, so their handoff is never between versions.
