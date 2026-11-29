# The routine catalogue's entries, page and install

Built from `2026-11-28-onboarding-in-magnus` and the proposal's "C1. A
routine catalogue". These are the choices the build made.

Choice:

- **30 entries, one file each** in `catalog/routines/<id>.toml`, compiled
  into the server like the connector catalog. `crates/magnus/src/routines.rs`
  checks them when the server starts (`serve`) and when a release checks
  the server (`check`). A bad entry, or a connector in `requires` that the
  catalog does not ship, stops it and names the file. A unit test fails
  when a file in the folder is not compiled in.
- **`when` uses the schedule API's own words** (`daily_at`: "weekdays
  08:00", "weekly mon 09:00", "monthly 25 09:00", "17:30"), or
  `on-demand`. The proposal's event triggers ("an invoice passes its due
  date") are written as a daily sweep, because schedules are what Magnus
  has. `once` is refused: a catalogue routine repeats.
- **Instructions say the work and what done looks like.** Every entry that
  drafts something says "stays a draft for my approval" as part of done,
  and a test holds every entry to it. The loader refuses reasoning-script
  words ("think about", "step by step").
- **Receivables and Payables work from the mailbox.** The catalog ships no
  accounting connector (no Xero or QuickBooks), so those entries require
  mail, where invoices and remittances arrive. An accounting connector can
  be added to their `requires` when one ships.
- **`principal` is `person` only.** The company's Magnus is not built; the
  loader refuses `company` until it is. The proposal's `mode` (Handle it
  or Just track) is left out until there is a mode to set.
- **The wire type** is `routines::Catalogue`. `requires` is a list of
  `{ id, name, connected }`, so the page can say which app to connect and
  link it, and can install a per-account entry once for each connected
  account. Instructions are included, for the install.
- **The page is `#/routines`** (`routine-catalogue.js`, `routines.css`):
  "Ready to install" then "Connect an app to use", each by category.
  Install opens the entry in place with its inputs (defaults filled in)
  and its time. It makes one schedule per connected account for a
  per-account entry, titled with the account's app, otherwise one titled
  with the entry. An on-demand entry starts a chat with its instructions.
  The installed routine is an ordinary schedule from then on.
- **Explore shows four routines** the person can install, with "Browse
  routines". The Explore nav item stays lit on `#/routines`.
- **Removed with `PLAYBOOKS`:** the hero's starter cards and category tabs,
  Explore's filterable card grid, its filter animation
  (`aurora-explore.js`) and its browser tests, the card images, their
  styles, and the "playbooks" words. "Find automations" and "All
  playbooks" on the hero are now one "Browse routines" link. The
  "playbook lessons" in Settings › Memory are a different feature and
  stay. `ci/retired.txt` holds the removed names at zero.

Reason: each follows from the decision to replace `PLAYBOOKS` with a
catalogue served as one Rust wire type, from the schedule API Magnus
already has, and from replaced-means-removed.
