# Channel review fixes

2026-12-05. A review of the chat channels (Telegram, Slack) after the one
outbox and one intake (2026-12-04-one-channel-outbox-and-intake.md) found
four bugs.

## What was wrong

1. **Morning briefs collided in the outbox.** The brief's key is
   `morning_brief:<local date>`, and the outbox kept progress per
   (channel, key) with no person. Two people briefed on the same channel and
   day shared one record: the second person's brief was taken as sent without
   being sent (or only its later pieces went), and the first person's
   failures counted against the second.
2. **A forward reached running work as the person's words.** A message
   passed on from someone else (a Telegram forward, Slack's Send to Magnus)
   started its turn untrusted, but the same text then went to every task
   running in that conversation in a notice, "The person sent a new message
   ...: {text}". The notice does not taint the run that reads it, so a
   stranger's instruction reached a clean running task with the person's
   authority.
3. **A Slack mention's answer used the wrong workspace's token.** It was
   posted with the install of the workspace the person is linked in now. A
   person who relinked to another workspace before the answer was ready had
   it fail every try and given up.
4. **A busy voice service read as audio that could not be made out.**
   Speech to text mapped every non-success answer, 429 included, and a
   request that timed out waiting in the service's queue, to a failure.

## The choice

1. The outbox keys progress by (person, channel, key): `Book::of`,
   `Book::gave_up` and `due` take the person, as `failed` and `send` already
   did. The person comes from the events that already carry it
   (`PieceSent`, `SendFailed`, `SendGaveUp`), so no event kind changes and
   the log replays into the new index as it is. No caller can collide,
   whatever key it picks.
2. When the message is someone else's, running work hears only that the
   person passed on a message from someone else and that a new turn reads it
   as other people's words; never its text. The person's own messages and
   edits are passed on with their words as before.
3. A posted answer goes with the install of the workspace the mention came
   from (`AskedIn.workspace`), keeping the check that the install and the
   person's binding still exist. An answer held back for the asker still
   goes to their DM where they are linked now.
4. 429 and a request timeout are `HearError::Busy` ("speech to text is busy;
   try again in a moment"), as `speak` already treats them. Other failures
   stay `Failed`.

## Tests

- `morning_brief::tests::two_people_briefed_the_same_morning_each_get_their_whole_brief`
- `chat_turn::tests::a_forward_reaches_running_work_without_its_words`
- `channels::slack::tests::a_mention_is_answered_with_its_own_workspaces_install_after_a_relink`
- `voice::tests::a_busy_voice_service_is_busy_and_only_a_failure_failed`

Each fails without its fix.
