# Plan: "appliance" becomes "server" in the code

"Server" replaced "appliance" in what users read (teams-says-server-not-appliance).
The code still says appliance about 1,350 times (`ci/retired.txt`), plus about 470
times in `docs/`. Most of it is names and comments. A few places are stored or
crossed between programs, so changing them in one step would break a running
host or an installed app. This plan renames everything in two releases. A
reader is kept only where old data on disk needs one.

## What is where (2026-11-28)

| Where | Matches | Kind |
|---|---|---|
| `tests/scratch` | 686 in 141 files | the `Appliance` test harness, test names, comments |
| `crates/magnus` | 248 in 84 files | `cfg.appliance`, comments, the `x-magnus-appliance` header |
| `tests/invariants` | 173 in 21 files | the harness itself (`src/appliance.rs`, `bin/appliance.rs`, binary `magnus-appliance`); owner-only |
| `desktop/tests` | 83 | fixtures and comments |
| `desktop/src-tauri` | 74 | the store's `appliance` field, `pin::is_public_appliance`, the JSON it gives the page |
| `release/`, `.github/` | 56 | `to-appliance.sh`, `appliance-programs`, `admin-on-appliance`, `MAGNUS_APPLIANCE_VERSION`, package names |
| `desktop/ui` | 37 | `App.appliance`, comments |
| `brokered`, `eval`, `config`, `sandbox`, others | about 75 | comments, two install-script defaults |
| `docs/`, `progress/` | about 525 | words |

## What is stored or crossed between programs

1. **The config section.** Production's `~/.magnus-teams/magnus.toml` has an
   `[appliance]` section, and so does every test config the harness writes.
   The new name is `[server]`, and the field reads `appliance` as an alias.
   A config that has both is refused at startup.
2. **The release channel on disk.** The running server's updater looks for
   releases in `<updates>/appliance/` (with `test/` and `development/` under
   it), and `computerd` reads the same folder, which `install-computerd.sh`
   resolved and wrote into `/etc/magnus/computerd-update.toml` (changing it
   there is a sudo reinstall, the owner's). Every reader takes the package's
   name from the manifest's `file`, so `magnus-appliance-<v>.tar.gz` becoming
   `magnus-server-<v>.tar.gz` needs no reader. The folder needs no reader
   either: the first `publish.sh` that writes `server/` (step 2) first moves
   `appliance/` to `server/` and leaves `appliance` as a link to it, so the
   server running the release before and `computerd` still find every new
   release through the old path. The link stays until `computerd` is
   reinstalled with the new folder.
3. **The desktop app's own store.** `store.rs` keeps the address under
   `appliance` in the app's config file on each person's computer. It
   becomes `server` with `#[serde(alias = "appliance")]`, kept as a reader
   for good, like an event reader, because those files are never migrated
   for the person.
4. **What the desktop shell hands its page.** `{ person, appliance }` from
   `lib.rs` and `bridge.js`. Not crossed: the app's page is bundled with its
   shell (`frontendDist` is `../ui`), and in a browser the page and
   `bridge.js` come from the same server. Renamed directly in step 2.
5. **The `x-magnus-appliance` header.** Only the server writes it and only a
   scratch test reads it, so it is renamed `x-magnus-server` in one step.
6. **Install-script defaults.** `install-voice.sh` and `install-whisper.sh`
   default to `$HOME/.magnus-appliance/…`, which is magnus-claude's folder on
   this host, not this server's. They should default to the configured
   state dir. That is a fix in its own right, with no reader.
7. **Local storage in the page.** Keys are built from the server's address
   (`magnus.ui.v2.<address>.<person>`), never from the word, so nothing
   moves.
8. **Events.** No event kind or field is named appliance, so nothing in the
   log changes.

## Steps

1. **Release A** (one commit, released 2026-11-28).
   - The config section is read as `[server]` or `[appliance]`; a config with
     both is refused as a duplicate. From then on the owner can rename
     production's section whenever convenient.
   - The install-script defaults move to `$HOME/.magnus-teams/`.
   - Nothing else had to go first: no older program reads anything step 2
     writes except the release folder, which the link covers.
2. **The rename** (one commit, landed 2026-11-28; production's section was
   renamed `[server]` the same day).
   - Every identifier, test name, comment and file name in `crates`,
     `desktop`, `release`, `.github`, `brokered`, `eval`, `sandbox` and
     `config`.
   - `publish.sh` writes `server/` and `magnus-server-*`, moving `appliance/`
     there first and leaving the `appliance` link.
   - The store field becomes `server` with its `appliance` alias, and the
     shell hands the page `server`.
   - `release/to-appliance.sh` becomes `to-server.sh`, `appliance-programs`
     becomes `server-programs`, and `admin-on-appliance` becomes
     `admin-on-server`, with the workflow's references and
     `MAGNUS_APPLIANCE_VERSION`.
   - The config struct `Appliance` becomes `ServerSection` (`ServerConfig` is
     rustls' type beside it in `tls.rs`).
   - The docs' words change too.
   - `tests/scratch` says server except where it names the harness, which
     moves with step 3.
3. **The harness patch (owner).** `tests/invariants/src/appliance.rs`
   becomes `server.rs`, and `Appliance` becomes `TestServer`. The binary
   `magnus-appliance` becomes `magnus-test-server`, with its bin file and
   173 words, with the harness's names in `tests/scratch`. It is
   `docs/proposals/2026-11-28-harness-server.patch`, for `git apply`, since
   `.claude/settings.json` denies me those files.
4. **Remove what is left of the old name.**
   - The config alias and the three scripts' fallback can go: production's
     `magnus.toml` says `[server]` since 2026-11-28.
   - The `appliance` link goes after the owner reinstalls `computerd` with
     the `server/` folder.
   - The store alias stays, like an event reader.
   - The `appliance` entry of `ci/retired.txt` then counts only that alias.

## What the owner is asked for

- Apply the harness patch (step 3) when it is ready.
- Rename `[appliance]` to `[server]` in production's `magnus.toml` once
  release A is on production. Until then the alias reads it.
- After step 2, reinstall `computerd` with the `server/` folder, so the
  `appliance` link can go.
