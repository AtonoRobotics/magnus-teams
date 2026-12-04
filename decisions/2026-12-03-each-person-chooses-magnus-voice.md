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
