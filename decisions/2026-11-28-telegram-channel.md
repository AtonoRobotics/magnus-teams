# Telegram is a channel on a shared channel core

Built from `docs/proposals/2026-11-28-learn-from-town-onboarding.md`, C2
and "What the three change in memory and context", and
`2026-11-28-onboarding-in-magnus`. Slack is built next on the same core.

Choice:

- **One channel core** (`crates/magnus/src/channels/`). One event kind,
  `channel`, with changes `linked`, `unlinked`, `thread_started`, `polled`,
  `delivered`, `ask_sent`, `answered` and `ask_settled`, projected into
  `State.channels`. An external account maps to exactly one person, and a
  person has at most one account per channel: a new link replaces their
  old account (`unlinked` with `by: "replaced"`), and an account already
  someone else's is refused until it is unlinked. A channel implements
  `Outbound` (say, ask, settle); `deliver::sweep` works for any channel.
- **One-time links live in memory only** (`Links`), for
  `LINK_TOKEN_MINUTES` (10). A link is minutes long, so a restart that
  forgets one costs a click; keeping tokens out of the log keeps a usable
  credential out of a permanent record.
- **Long polling only.** `getUpdates` with the offset kept in the log
  (`polled`, written before each update is handled, so a crash never runs
  a message twice). No inbound port and no webhook in this change.
- **A linked account's message is that person's chat message**, through
  `Kernel::chat_say` with the person as actor, exactly as the app's send.
  It goes into one conversation per person per channel, made on the first
  message (again if they deleted it), titled "Telegram". The proposal also
  says "the same conversation the app shows": it is in the app's list, and
  its runs recall the same memory as any other.
- **What Magnus says there goes back out**: each answer of a turn once it
  ended, and each result of work started there, sent once (`delivered`),
  split at Telegram's 4096 UTF-16 units.
- **Voice notes** go through the existing speech to text (`speech::transcribe`,
  10 MB limit); a server without `[speech]` says so and runs nothing.
  **Photos and documents** become the person's uploaded file through
  `library::add_file` (20 MB, the Bot API's download limit) and are given
  to the turn as the app gives an upload. A forwarded message is labelled
  as someone else's words before it reaches the turn.
- **Asks go out with buttons**: approvals (Approve, Reject, and Change to
  the app's `#/approve?ask=` when `[server] public_url` is set),
  interruptions, and anything a run is stopped waiting on (with Open in
  Magnus). None goes out in the person's quiet hours, and one with a
  `notify_at` in the future waits; the interruption budget already turned
  anything over it into an observation, which never goes out. Asks made
  before the account was linked stay in the app.
- **A press decides through `Kernel::respond`**, the app's own path, as
  the person, under the same decide lock: a second press gets "already
  decided". The press checks the binding, that the ask is the person's and
  that it is the message it was sent as. `answered` records that it came
  from Telegram; the message is edited to show the outcome, and an ask
  decided in the app is edited the same way.
- **Only private chats are answered.** Groups wait for the company's
  Magnus and its scope (C2).
- **Settings**: a Channels card in Notifications (`desktop/ui/channels.js`),
  shown only for a channel the server offers, with the line "Telegram bot
  chats are not end-to-end encrypted." The onboarding screen calls the
  same `Channels.list()` and `Channels.connect("telegram")`.

Reason: the owner ranked Telegram first and asked for Slack next on the
same core. Every piece reuses a path Magnus already has (chat send,
`respond`, the hours settings, speech to text, uploads), so a Telegram
message and a Telegram approval mean exactly what the app's do.

## Owner steps to turn it on

1. In Telegram, open @BotFather, send `/newbot`, give it a name
   ("Acme Magnus") and a username ending in `bot` (`acme_magnus_bot`).
   Keep privacy mode on (the default). BotFather gives a token.
2. Put the token in the server's vault under **`telegram_bot_token`**: as
   the owner, `PUT /v1/secrets/telegram_bot_token` with
   `{"value": "<token>"}`, for example from the server itself:
   `curl -X PUT http://127.0.0.1:<port>/v1/secrets/telegram_bot_token -H 'authorization: Bearer <owner token>' -H 'content-type: application/json' -d '{"value":"<token>"}'`.
3. Add to the server's config and restart:
   ```toml
   [telegram]
   enabled = true
   bot_username = "acme_magnus_bot"
   ```
   The token is read again every 30 seconds, so changing it needs no restart.
4. Each person links their own account in Settings → Notifications →
   Channels → Connect, then presses Start in Telegram.

## Left

- A webhook for cloud servers (needs the public URL and Telegram's
  secret-token header); long polling works everywhere meanwhile.
- Answering a question or giving a reason on Reject from Telegram: those
  open the app.
- Groups linked to a company or project.
- Offering an unlinked channel again when a needs-you item waits a day (P2).
