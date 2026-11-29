# How the onboarding flow, the welcome groups and the You page are built

Builds `2026-11-28-onboarding-in-magnus`. Choices the spec left open:

- **One full window, not a modal card.** The flow is a `<dialog>` that
  covers the window: the step's headline on the left, its content on the
  right, dots and a back arrow on top, and the leaving button bottom right.
  It reads as a first run, not as a settings box. Below 760px it is one
  column with the button kept in view.
- **"Skip for now" turns into "Continue"** on the first two screens once
  something there is connected. Your hours has "Confirm", which saves the
  zone and the hours in one `PUT /v1/preferences`, and "Skip for now".
  Nothing is saved by skipping. (Your hours is now How you work, with
  About you and Your company before it:
  2026-11-29-onboarding-gathers-context.)
- **The zone filled in** is the device's, unless the person chose one
  themselves (`timezone_explicit`). Their choice is not overwritten by a tap.
- **Phone approvals are a link with Copy.** The app has no QR library, and
  adding one for a link the person can copy was not worth a dependency.
- **A channel row is drawn only when the server offers it** (`available`
  in `GET /v1/channels`) and the app has `Channels`. A 404 or no `Channels`
  draws the phone row alone. The fields read are `name`, `title`,
  `available`, `linked` (or `connected`).
- **"Keep running" means a schedule:** an offer with `schedule`,
  `every_minutes` or `daily_at`. Open suggestions carry their timing as
  `every_minutes`/`daily_at` (`suggestions.rs`); `schedule` is what a
  confirmed one gets. Reading all three groups both.
- **The welcome grouping wraps the personal chat's conversation**
  (`welcome.js`, `Welcome.wrap`) for the thread `GET /v1/onboarding` names.
  It reorders the offer cards where the first one stood and adds a heading
  before each group. Other conversations are passed through unchanged.
- **Finish setup** reads `GET /v1/onboarding` again and opens
  `welcome_thread`, or the new chat when there is none.
- **"Find me something to take on" sends the request** and opens its
  conversation: tapping it is the person starting that chat.
- **The You page's styles live with the flow** in `onboarding.css`: the page
  shows what the flow collects and draws the same rows.
- **The entry to the You page** is in Settings › Account, beside "Set up
  Magnus again". The sidebar is left as it is.
- **Retired names** (`ci/retired.txt`): the setup and discovery wizards,
  `WIZARD_TIERS`, `GUIDE_PLATFORMS`, `DISCOVERY_PROPOSALS`, the old guide
  helpers and the words "How Magnus Works" and "Pick a Task". What is left
  of them is in `discover.js`, which the routine catalogue replaces.

Reason: each choice follows from the spec and reuses what the app has. None
adds a promise about data, money or privacy.
