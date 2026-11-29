# Onboarding is built in Magnus, from the Town proposal

The owner, 2026-11-28: "Build it here in magnus. The new app is not yet
approved." The plan is `docs/proposals/2026-11-28-learn-from-town-onboarding.md`,
in the section "The onboarding, end to end". The Back-Office spec is not
approved, so its company page and Decide screen are not built.

Choice:

- **One onboarding flow replaces both wizards** in `desktop/ui/onboarding.js`:
  the setup wizard (Connect Apps, How Magnus Works, Pick a Task) and the
  discovery wizard. The flow had four screens. Every screen but the last can
  be skipped. (Superseded in part by 2026-11-29-onboarding-gathers-context:
  six screens now, with About you, Your company for an admin, and How you
  work in place of Your hours; discovery starts at the first connection
  of any app it can read.)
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
- **A welcome in the main conversation.** At first sign-in, the opener
  opens the person's main conversation with Magnus's welcome. The welcome
  lists Magnus's offers in two groups, "Keep running" and "Hand off now",
  each with Start and Not now. It ends with "I'm still reading your mail.
  I'll tell you when your page is ready." The same offers also appear in
  Explore's For you. Finishing the onboarding lands in this conversation.
  This supersedes `2026-11-21-ideas-go-to-explore` for the first-sign-in
  opener. (Owner, 2026-11-28: "The requirement I stated now is not
  refuted week old decision logs.")
- **Magnus learns about the person from their mail.** During discovery,
  Magnus reads the person's recent sent mail and calendar. It proposes
  "Magnus noticed" facts: role, working pattern, priorities and
  preferences. Each one needs at least two sources, and each source must
  quote the text it relies on. A proposal is not memory until the person
  taps Keep. Wrong rejects it, and Magnus doesn't propose it again from
  the same sources. When discovery is done, the person gets one notice:
  "Here's what I know about you". This supersedes the part of
  `2026-11-27-memory-is-what-the-person-said` that said nothing from mail
  may become a fact. A kept fact still counts as the person's own.
- **A "You" page** at `#/you` collects what Magnus uses about the person:
  hours and time zone, channels, connected accounts, "Magnus noticed" with
  Keep and Wrong, what Magnus remembers, and the person's routines.
- **The routine catalogue** (`catalog/routines/*.toml`, served as one Rust
  wire type) replaces `PLAYBOOKS` in `discover.js` and the wizard's
  `DISCOVERY_PROPOSALS` and `WIZARD_TIERS`. All three are removed.
- **Telegram is the first channel.** It is a bot. Each Telegram account is
  bound to one person with a one-time link. A message from a bound account
  is that person's chat. Asks reach the person in Telegram with buttons.
- **Magnus's own Slack app is built now** (owner: "add the Slack bot
  too"), on the same channel core as Telegram. It runs as an app with its
  own bot user, the way Claude's Slack app works. People can DM it,
  @mention it in a thread, or use "Send to Magnus" on any message. Asks
  arrive with buttons. A Slack user is linked by verified email, or by a
  one-time link. Turning it on needs bot scopes, an events URL, an
  interactivity URL and the shortcut added to the Slack app registration.
  That is the owner's step.
- **iMessage waits for a macOS build.** It needs an Apple Developer
  account, which is the owner's step.

Reason: the owner ranked the routine catalogue, iMessage and Telegram first,
and asked for the onboarding in Magnus now. Every piece reuses what Magnus
already has: connectors, prefs, the timezone card, mobile approvals,
suggestions and schedules. Nothing old is kept beside its replacement.
