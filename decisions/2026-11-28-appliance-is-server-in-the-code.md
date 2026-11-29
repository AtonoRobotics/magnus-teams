# "Appliance" is "server" in the code

Step 2 of `docs/proposals/2026-11-28-appliance-to-server.md`. Users have read
"server" since 2026-11-11; now the code, scripts, workflow and docs say it
too.

## Choice

- Every name, comment, test name and file name in `crates`, `desktop`,
  `release`, `.github`, `brokered`, `eval`, `sandbox`, `config` and `docs`
  says server. `release/to-appliance.sh` is `to-server.sh` and
  `release/appliance-programs` is `server-programs`; the workflow passes
  `MAGNUS_SERVER_VERSION`; packages are `magnus-server-<version>.tar.gz`;
  the header is `x-magnus-server`; the backup status says `on_server_disk`.
- The config struct is `ServerSection`, the `[server]` section, so it is not
  mistaken for rustls' `ServerConfig`, which `tls.rs` uses beside it.
- Releases are published under `<updates>/server/`. The first publish moves
  `appliance/` there and leaves `appliance` as a link, so the release before
  this one and `computerd` find this one. Packages are found by each
  manifest's `file`, so their new name needs no reader.
- What keeps the old word, each a reader of something already written:
  - the config's `appliance` alias, until production's `magnus.toml` says
    `[server]`;
  - the three scripts that read that config (`to-server.sh`,
    `provision-registrations.sh`, `eval/plain/run.py`), for the same time;
  - the desktop store's `appliance` alias, for good: each person's app file
    is never rewritten for them;
  - the `appliance` link and the code in `publish.sh` that makes it, until
    `computerd` is reinstalled with `server/`.
- The checks that the page, the terms and the harness never say "appliance"
  (`wording-check.mjs` and two assertions) are deleted: the retired-names
  ratchet now holds the word's count down everywhere.
- `tests/scratch` says server except where it names the owner-only harness
  (`Appliance`, its module, the `magnus-appliance` binary). The harness
  rename, with those names in `tests/scratch`, is a patch for the owner;
  `progress/`, `decisions/` and applied patches are records and keep their
  words.
