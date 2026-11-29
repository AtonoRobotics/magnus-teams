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
   it), for packages named `magnus-appliance-<version>.tar.gz`. `computerd`
   builds the same name (`self_update.rs`), and `install-computerd.sh` is
   given the folder. The running server and the running `computerd` are the
   ones that must find the next release. So both names are published for
   one release:
   - **Release A** (the transition) is published under `appliance/` as
     today. Its updater and `computerd` read `server/` first, then
     `appliance/`, and either package name.
   - **Release B** onward is published under `server/` only, with
     `magnus-server-<version>.tar.gz`.
   - Once production runs A or later, the fallback to `appliance/` and the
     old package name are deleted (step 4).
3. **The desktop app's own store.** `store.rs` keeps the address under
   `appliance` in the app's config file on each person's computer. It
   becomes `server` with `#[serde(alias = "appliance")]`, kept as a reader
   for good, like an event reader, because those files are never migrated
   for the person.
4. **What the desktop shell hands its page.** `{ person, appliance }` from
   `lib.rs` and `bridge.js`. The page reads `server`, falling back to
   `appliance` for apps older than release A. The fallback goes when
   `MIN_APP` (now 0.5.0) passes release A.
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

1. **Transition release A** (one commit, its own release).
   - The config `server` section with its `appliance` alias, and the refusal
     of both.
   - The updater and `computerd` read `server/` then `appliance/`, with either
     package name.
   - The store alias, the page's fallback, the header rename, and the
     install-script defaults.
   - Tests: a config with `[appliance]` still loads, one with both is
     refused, and a release found under either folder and name installs.
   - Released and followed to production as usual.
2. **The rename** (one commit, after A runs on production).
   - Every identifier, test name, comment and file name in `crates`,
     `desktop`, `release`, `.github`, `brokered`, `eval`, `sandbox` and
     `config`.
   - `publish.sh` writes `server/` and `magnus-server-*`.
   - `release/to-appliance.sh` becomes `to-server.sh`, `appliance-programs`
     becomes `server-programs`, and `admin-on-appliance` becomes
     `admin-on-server`, with the workflow's references and
     `MAGNUS_APPLIANCE_VERSION`.
   - The config struct `Appliance` becomes `ServerConfig`, because `Server`
     is already the test server's name.
   - The docs' words change too.
   - `tests/scratch` moves to the renamed harness. That needs step 3 in the
     same commit.
3. **The harness patch (owner).** `tests/invariants/src/appliance.rs`
   becomes `server.rs`, and `Appliance` becomes `TestServer`. The binary
   `magnus-appliance` becomes `magnus-test-server`, with its bin file and
   173 words. I will write it as a `git apply` patch, and the owner applies
   it before step 2's commit, since `.claude/settings.json` denies me those
   files.
4. **Remove the transition readers** once production runs A or later.
   - The `appliance/` folder fallback and the old package name go.
   - The page's `appliance` fallback goes once `MIN_APP` is past A.
   - The config alias goes after the owner renames the section in
     production's `magnus.toml`. That is a host change, so it is the owner's
     (a one-line edit, `[appliance]` to `[server]`).
   - The store alias stays.
   - The `appliance` entry of `ci/retired.txt` then counts only the readers
     left.

## What the owner is asked for

- Apply the harness patch (step 3) when it is ready.
- Rename `[appliance]` to `[server]` in production's `magnus.toml` after
  release A is on production. Until then the alias reads it.
