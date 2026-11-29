# Onboarding is built in Magnus, from the Town proposal

The owner, 2026-11-28: "Build it here in magnus. The new app is not yet
approved." The plan is `docs/proposals/2026-11-28-learn-from-town-onboarding.md`,
in the section "The onboarding, end to end". The Back-Office spec is not
approved, so its company page and Decide screen are not built.

Choice:

- **One onboarding flow replaces both wizards** in `desktop/ui/onboarding.js`:
  the setup wizard (Connect Apps, How Magnus Works, Pick a Task) and the
  discovery wizard. The flow has four screens. Every screen but the last can
  be skipped.
  1. **Your accounts.** Connect work mail and calendar. Each connected
     account shows its address, and one line of privacy terms sits under
     the buttons.
  2. **Reach your Magnus.** Phone approvals, plus each channel the server
     offers (Telegram first). A row for a channel the server doesn't offer
     is not drawn.
  3. **Your hours.** Time zone and working hours, filled in from the device
     and confirmed with one tap. They are saved to the existing settings.
  4. **Your Magnus.** Magnus's ideas, grouped into "Keep running" (a
     suggestion with a schedule) and "Hand off now" (one task). Under them
     are "Browse routines" and "Find me something to take on".
- **Ideas stay in Explore.** The last screen shows the For you items. It
  opens no conversation and posts no welcome message
  (`2026-11-21-ideas-go-to-explore`: "Put them in Explore, no new
  threads"). "Find me something to take on" is a chat the person starts
  themselves.
- **A "You" page** at `#/you` collects what Magnus uses about the person:
  hours and time zone, channels, connected accounts, what Magnus remembers
  (facts the person stated) and their routines. Facts are still only what
  the person said (`2026-11-27-memory-is-what-the-person-said`). The
  proposal's "Magnus noticed" facts, inferred from mail, are not built,
  because they would reverse that ruling.
- **The routine catalogue** (`catalog/routines/*.toml`, served as one Rust
  wire type) replaces `PLAYBOOKS` in `discover.js` and the wizard's
  `DISCOVERY_PROPOSALS` and `WIZARD_TIERS`. All three are removed.
- **Telegram is the first channel.** It is a bot. Each Telegram account is
  bound to one person with a one-time link. A message from a bound account
  is that person's chat. Asks reach the person in Telegram with buttons.
- **Magnus's own Slack app comes next**, on the same channel core. Turning
  it on needs bot scopes, an events URL and an interactivity URL added to
  the Slack app registration. That is the owner's step.
- **iMessage waits for a macOS build.** It needs an Apple Developer
  account, which is the owner's step.

Reason: the owner ranked the routine catalogue, iMessage and Telegram first,
and asked for the onboarding in Magnus now. Every piece reuses what Magnus
already has: connectors, prefs, the timezone card, mobile approvals,
suggestions and schedules. Nothing old is kept beside its replacement.
