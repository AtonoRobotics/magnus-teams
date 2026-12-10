# Voice turns heard clearly, answers spoken without gaps

2026-12-10. The owner: "magnus-teams voice prompt is very difficult to use.
It does not understand a lot of my words. The voice response is often
choppy and cuts out."

## What was wrong

The voice service's log on Strix Beta (Dec 3 to Dec 7) showed turns of
16 to 29 s sent to be written down, for short things said. Between turns
the recorder ran for up to 20 s, so each turn carried the room and Magnus's
own voice from before it. Whisper wrote those down too, or lost the
person's words among them, and with no language named it guessed one from
a few words. A pause of 0.9 s ended a turn, so a sentence with a pause in
it was sent as two.

The voice makes a sentence's first 0.3 s of sound 0.3 s after it is asked
for, and the next 0.6 s about 0.4 s later. The player started the first
chunk at once, so it ran out before the next came: every sentence stuttered
after its first word. Each sentence was asked for only when the last had
all arrived, adding a round trip and the next first chunk between
sentences. Its pace is 0.72 of real time in the middle and 0.94 at the
90th percentile, so the gap was often heard. Each piece of 44.1 kHz sound
was also resampled on its own to the speakers' rate, which can click where
pieces meet. And an answer whose run ended before its last words streamed
to the app was spoken without them.

## What changed

- A voice conversation keeps the microphone's own samples and sends only
  the turn: from half a second before speech was noticed to the silence
  after it, as 16 kHz WAV. A turn ends after 1.2 s of silence.
- The app tells speech to text the system's language (`en` from `en-US`),
  for voice conversations and dictation; the server passes it to the
  service as `Content-Language`, which a service from before ignores, and
  the service passes it to Whisper and asks it to write down, never
  translate. Telegram and Slack notes
  name none, and Whisper still detects theirs.
- `/v1/transcribe` takes bodies up to the 10 MB of audio the service
  already accepted; it had kept axum's 2 MB.
- The player puts sound 0.25 s ahead only when nothing is playing, plays at
  the voice's 44.1 kHz, and asks for the next sentence as soon as the one
  before starts to sound. The service makes one at a time, so it starts the
  next the moment the last is made.
- When an answer ends, what was not yet heard is taken from the answer as
  written, when that continues what was streamed.

`desktop/tests/voice-player-check.mjs` plays three sentences at the
service's measured pace with no gap; `voice-talk-check.mjs` checks the turn
sent is the turn, in the language, and that the end of an answer is spoken.
