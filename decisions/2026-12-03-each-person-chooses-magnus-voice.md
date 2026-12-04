# Each person chooses the voice Magnus speaks in

2026-12-03. The owner: "There should be configuration under settings to
change the voice."

Settings has a Voice tab (`desktop/ui/voice-settings.js`). It offers the
voice service's English voices: Emma (American), Charlotte and George
(British). These are Ming-3.0-tts's built-in English voices
(decisions/2026-12-03-voice-conversations.md). The choice is the person's
own, kept as their `voice` preference, so every app and browser they use
hears the same voice, and nobody's choice changes anyone else's. Choosing a
voice plays a short sample in it, and "Hear it" plays the sample again.

The server sends the person's voice with every piece it asks the service
to speak (`POST /speak {"text", "voice"}`). The service refuses a voice it
does not have. For Ming, a voice is only a word in its instruction, so
changing voices costs nothing per sentence. The service warms each voice
when it starts.

This replaces the service's single voice for the whole server (its
`--voice` option, set at install). That option is removed. A request that
names no voice gets Emma, as before.

The list of voices is defined once in Rust (`voice::VOICES`, served at
`GET /v1/voices`). The service lists the same names (`voice/speak.py`). A
server with no voice service shows why there is no choice: the app then
speaks in its system's own voice.

## Speed

The owner: "add a speaking speed setting too." Settings › Voice has a
speed from 0.75× to 1.3× of the voice's own pace (`voice_speed`), sent
with the voice on every piece (`"speed"`). Changing it plays the sample.

Ming's own speed control (`慢速` / `快速`) is trained for cloned voices.
On its named voices it hardly moves: measured on Emma, fast was 6% quicker
and slow 3% slower. The service therefore stretches the speech in time
without changing its pitch (WSOLA, audiotsm 0.1.2, MIT; `voice/pace.py`),
chunk by chunk as it is made. The first sound still comes in 0.3 s, and
Whisper writes down stretched speech word for word at both ends.

1.3× is the top because the voice is made in 0.7 of its playing time:
at 1.3× a sentence of 4.6 s took 4.3 s to make, and any faster it would
be heard before the next was ready, with gaps between sentences.

A yes or no now fits only a setting that is one. Before, any setting
took `true` or `false`, so a speed or a voice could have been stored as one.

## Two voices made for Magnus

Ming has only three English voices of its own. It can also make a voice
from a description, and then copy a recording's voice for each sentence.
The owner heard four voices made that way and chose two: Daniel ("a warm,
calm American man in his thirties with a clear, friendly, natural
conversational voice") and Olivia ("a cheerful Australian woman in her
thirties with a bright, clear voice and a natural Australian accent").

Each was made once from its description. That recording is kept
(`voice/voices/`), and every sentence copies its voice. A description
alone would come out a little different each time, so these voices stay
the same from one sentence to the next and from one install to the next.
The service encodes each recording once, when it starts, with a fixed
draw of the encoder's noise. On Strix Beta, at normal speed, they start
in 0.3 s and are made in about 0.75 of their playing time, against Emma's
0.7. Whisper writes them down word for word.

The voices are listed in Rust (`voice::VOICES`) and in the service
(`voice/speak.py`). A test holds the two lists the same and checks that
every voice made for Magnus has its recording.
