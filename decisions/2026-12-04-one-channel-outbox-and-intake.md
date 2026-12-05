# One channel outbox and one channel intake

2026-12-04. From the architecture review of the kernel (candidates 4 and 5,
approved by the owner). Telegram and Slack each sent and took messages in
their own copy of the same steps, and the copies differed where it mattered.

## What was wrong

Going out:

- A Slack mention's answer was checked again and posted again every sweep
  (3 seconds) while Slack refused it (the bot taken out of the channel, the
  channel archived): the thread read, the outgoing classifier and an Auto
  Review model call each time, for ever, and the asker heard nothing.
- A long answer goes out in pieces. When piece 2 failed, piece 1 was already
  public; the retry posted piece 1 again, or the next Auto Review (not
  deterministic) held an answer half of which was out.
- The same in the DM delivery (`deliver::replies`, `Delivered` written only
  after every piece) and in `Outbound::say` on both channels: a Telegram user
  who blocked the bot was retried every 3 seconds, and a failure midway sent
  the earlier pieces again. Asks and their outcome edits were retried every
  sweep too.

Coming in:

- A Telegram forward ran as the person's own words, with their full trust.
  Only a line "I forwarded this message from someone else" marked it. Slack's
  Send to Magnus started untrusted. A stranger's instructions forwarded on
  Telegram were a prompt injection with the person's authority.
- Only the app's own route refused writing into a chat the person had
  shared (409). After sharing their Telegram or Slack conversation, the next
  channel message started a turn in the private thread the app now hides.
- A Slack DM's files were kept one by one, so a refused second file left the
  first kept with no turn. Both channels told any refusal as "too large".
  Files were filed under the channel's conversation before the turn, which
  could then fall back to a new thread, leaving them in the old one.
- A busy speech to text (its 4 slots are shared with the app) was told as "I
  could not make out that voice note", and the message dropped; the app
  answered 503. The channels capped audio at 10 MB, the app at its body limit.
- A shared chat refuses a request holding a credential; a Slack @mention did
  not.

## The choice

**`channels/outbox.rs`**: every channel message goes out through it, keyed
on its channel (`entry:`, `answer:`, `ask:`, `settle:`, the morning brief's
own). Each piece sent is recorded (`PieceSent`), so a retry goes on from the
first piece not sent. A failure is recorded (`SendFailed`) and tried again
after `SEND_RETRY_AFTER_SECS` (60 s). After `SEND_TRIES_MAX` (5) the message
is given up (`SendGaveUp`) and the person is told in the app with a notice,
in the same write, once until something goes out on that channel again: a
blocked bot does not make a notice per message. A mention's answer given up
is `Replied { posted: false }`, "it could not be posted", as a shared chat's
answer that could not be posted is held for its asker. An ask or an outcome
edit given up is not told: it is in the app already. The checks on a
mention's answer run once and their verdict is recorded (`Checked`); a retry
sends what they decided. The gate itself is one call (`mention::gate`),
unchanged. Telegram and Slack are the two adapters behind `Outbound`, which
now splits (`pieces`) and says one piece (`say`).

**`channels/intake.rs`**: every channel hands it one message (`Incoming`):
the words, whether they are someone else's passed on, the files fetched. It
picks the thread (the channel's conversation while the person may still
write in it, else a new one), checks every file before any is kept, and
starts the turn through `chat_say`. A refusal says which file and why
(`library::Upload::refusal`, the app's own rule). Voice: `voice::transcribe`
returns `HearError` (off, busy, too long, failed), and the intake's
`unheard` says the same for each on every channel; busy says to try again.
The app's route maps it the same (503, or 413 for too long). Audio is capped
at `voice::AUDIO_MAX_BYTES` (10 MB) everywhere.

**The thread rule is `chat_say`'s.** `Kernel::closed` (deleted, not the
person's, or shared) is checked by `Origin::Message` when the turn is
admitted, for an existing thread, so the app, the channels and anything else
writing a message keep one rule. `chat_say` takes one `chat::Message` and
returns the thread and task or why not (`Closed`). Files arriving with a
message are written in the same write as its turn (`Ready::before`): all or
none, in the turn's own thread.

A Slack @mention holding a credential is refused, told to the asker alone,
as a shared chat refuses one.

## Removed

`channels::turn::say`, `turn::hand`, `turn::conversation`, the per-channel
loops over pieces in `Outbound::say` and `mention::answer`,
`chat_say_with_reasoning`, the route's own shared-chat check,
`slack::files::Taken` and its `add_file` calls, Telegram's `add_file` call,
`telegram::inbound::VOICE_MAX_BYTES`, `slack::files::VOICE_MAX_BYTES`, the
channels' own NO_VOICE, UNHEARD, EMPTY and NOT_TAKEN texts.

## Kept as it was

- No event kind changed. `PieceSent`, `SendFailed`, `SendGaveUp` and
  `Checked` are new channel changes; `Delivered`, `AskSent`, `Replied` are
  written as before.
- The gate and its readers in `mention::gate` (another change moves them).
- Telegram's forward still says it was forwarded, now beside the untrusted
  label.

## Tests

`outbox_tests.rs`, with a channel in memory that fails on command: a retry
goes on from the first piece not sent; a failure waits; a message that never
goes out is given up with the person told once; one given up lets the next
go out. `slack_tests.rs`: an answer Slack will not take is checked once,
tried `SEND_TRIES_MAX` times, given up with a notice, and never tried again;
a mention holding a credential starts nothing. `intake_tests.rs`: a forward
runs untrusted; a message after the conversation was shared starts a new
one (and the app's route still answers 409); a second file refused keeps
nothing and says which and why, two good ones are kept in the turn's thread;
a busy speech to text is told as busy, too long as too long.
