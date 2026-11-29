# Magnus in Slack: its own Slack app on the channel core

Built from `docs/proposals/2026-11-28-learn-from-town-onboarding.md`, P2
"Magnus in Slack, the way Claude does it", on the channel core of
`2026-11-28-telegram-channel`. The owner asked for it ("add the Slack bot
too").

Choice:

- **One Slack app with a bot user**: the one the person-level connector
  already uses (`catalog/registrations.toml [slack]`), with bot scopes
  added (`channels::slack::BOT_SCOPES`): `app_mentions:read`, `chat:write`,
  `im:history`, `im:write`, `users:read`, `users:read.email`, the thread
  history scopes `channels:history`, `groups:history` and `mpim:history`,
  and `commands` for the message shortcut. The connector (`catalog/slack.toml`,
  `brokered/slack`) is unchanged: it stays the way to act *as* a person.
- **Installing from Admin.** Admin → Connectors → Magnus in Slack → Add to
  Slack opens Slack's OAuth v2 page with a one-time state (memory,
  `INSTALL_STATE_SECS`, 10 minutes, tied to the admin who pressed it).
  Slack sends the browser back to `<public_url>/oauth/slack/install`,
  which trades the code with the registration's client secret and keeps
  the workspace's bot token in the vault under `slack_bot_<workspace id>`
  (a JSON of token, bot user, app id and name). `installed` and
  `uninstalled` are channel changes. Starting an install and removing a
  workspace are admin changes (stepped up and audited, `ADMIN_CHANGES`).
  The browser comes back to the server, not the desktop's loopback, since
  the server finishes the exchange and the Events API needs the public
  address anyway.
- **Transport: the Events API and interactivity** on the public address
  (`/slack/events`, `/slack/interactivity`). Every request's `v0`
  signature is checked against `slack_signing_secret` in constant time,
  and one older than `REQUEST_MAX_AGE_SECS` (5 minutes) is refused. Slack's
  URL check is answered; everything else is answered at once and handled
  after, inside Slack's 3 seconds. An event Slack sends again is run once
  (its id is remembered `EVENT_REMEMBERED_SECS`). The three public paths
  pass the device-certificate gate, as the A2A endpoint does; each checks
  itself.
- **Who is asking.** A Slack account is `<workspace>:<user>` in the
  channel table. A user is bound to the one person whose email (in the
  server's directory) is the one Slack has confirmed (`is_email_confirmed`
  from `users.info`). Otherwise they are sent a private "Link your Magnus
  account" button with a one-time link (`Holder::Account`, 10 minutes),
  which opens `#/link/slack?code=` in Magnus, where the person signed in
  claims it (`POST /v1/channels/slack/claim`). Nothing runs until then. No
  one is bound by display name. Link in Settings finds the person's Slack
  user by email at once (`users.lookupByEmail`), or opens Magnus's DM.
- **A DM is the person's own Magnus**, run exactly as an app message
  (`channels::turn::say`, shared with Telegram), in one conversation titled
  "Slack". Answers, results and asks go back there through the same
  `deliver::sweep` as Telegram: asks as Block Kit with Approve and Reject,
  and Change to the app's `#/approve`; quiet hours and the interruption
  budget hold them; a press decides through `Kernel::respond` once,
  recorded as answered in Slack, and the message is updated with the
  outcome.
- **An @mention follows the shared-project rule.** The asker's own Magnus
  does the work as a task. It reads the thread it was mentioned in
  (`conversations.replies`, newest `THREAD_MAX_CHARS` kept) and nothing
  else of the channel; everything but the asker's request is labelled
  other people's words, and the run starts untrusted. Its person's memory
  is neither loaded nor added to (`State::asked_in_shared_place`, beside
  `in_project_channel`). The answer goes in the thread only after the
  outbound checks (`checked_send`: scrubber, taint, outgoing classifier,
  Auto Review, told it is posted to the people of that channel). An answer
  whose run read anything private (mail, files, private facts), or that
  the checks hold, goes to the asker alone in their DM, with why; one the
  scrubber flagged is not repeated there. That keeps "never answers from
  the asker's private mail or facts" without guessing what is private.
  `asked` and `replied` are channel changes, so a restart still answers.
- **Send to Magnus** (message shortcut `send_to_magnus`) hands the message,
  with its thread when Magnus is in that channel, to a new turn in the
  person's Slack conversation, untrusted from the start and labelled as
  someone else's words.
- **Slack's word "team"** (`team_id`, `team.id`) is its name for a
  workspace: `crates/magnus/src/channels/slack/` is exempt from the
  retired `teams` word, as the connector manifests are.

Reason: P2 asks for an app with its own bot user that people DM or
@mention, each request running for the person who asked, with the same
scope rule as @Magnus in a shared project. Every piece reuses what Magnus
already has: chat send, `respond`, the hours, the outbound checks, the
vault, the registration.

## Owner steps to turn it on

At api.slack.com/apps, in the Slack app whose client id is
`11834120966001.12476293303073`:

1. **App Home**: turn on the bot user (display name "Magnus") and the
   Messages tab, with "Allow users to send messages from the messages tab".
2. **OAuth & Permissions**:
   - Bot Token Scopes: `app_mentions:read`, `chat:write`, `im:history`,
     `im:write`, `users:read`, `users:read.email`, `channels:history`,
     `groups:history`, `mpim:history`, `commands`.
   - Redirect URLs: add `<public_url>/oauth/slack/install` (for this
     server, `https://teams.pyrallon.ai/oauth/slack/install`).
3. **Basic Information → Signing Secret**: put it in the server's vault
   under **`slack_signing_secret`**: as the owner,
   `PUT /v1/secrets/slack_signing_secret` with `{"value": "<secret>"}`.
   The client secret is the registration's, already in the vault as
   `registration_slack` where the connector works (Admin shows "Still
   needed" if not).
4. Add to the server's config and restart:
   ```toml
   [slack_bot]
   enabled = true
   ```
5. **Event Subscriptions**: on. Request URL `<public_url>/slack/events`
   (Slack checks it at once, so do this after steps 3 and 4). Bot events:
   `app_mention`, `message.im`, `app_uninstalled`.
6. **Interactivity & Shortcuts**: on. Request URL
   `<public_url>/slack/interactivity`. Create a shortcut: Message
   shortcut, name "Send to Magnus", callback ID **`send_to_magnus`**.
7. **Reinstall**: Slack asks for the new scopes. In Magnus, Admin →
   Connectors → Magnus in Slack → Add to Slack, and approve in Slack. The
   bot token lands in the vault as **`slack_bot_<workspace id>`**.
8. People with the same email in Magnus and Slack are linked on their
   first message; others press the link Magnus sends them.

Vault keys: `slack_signing_secret` (owner), `registration_slack` (client
secret, provisioned), `slack_bot_<workspace id>` (written by Add to Slack).

## Left

- **Socket Mode** for servers without a public address (the company's own
  app from a shipped manifest, its tokens in the vault). The Events API
  needs the public address meanwhile.
- **A report channel** an admin picks for the company's routines. It
  waits for the company's Magnus and its routines (C2).
- Files and voice notes sent in a Slack DM are not fetched yet (text only).
- Answering a question or giving a reason on Reject from Slack: those open
  the app, as on Telegram.
- Taking Magnus out of a workspace drops its token here; it does not call
  Slack to revoke it (the workspace's admin removes the app in Slack).
