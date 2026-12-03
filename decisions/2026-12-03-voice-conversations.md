# Voice conversations, in a realistic voice from our own GPU

2026-12-03. The owner asked for voice conversations with Magnus: "The voice
should use the best sounding model that fits this system. Realistic voice
is important." and "voice can run on Strixbeta or Alpha."

## What a voice conversation is

The talk button in a chat (`voice-talk.js`) holds a hands-free
conversation. The microphone listens all the time. Speech followed by
silence is written down and sent as the person's message, marked as said
aloud (`POST /v1/chat`, `"voice": true`, kept as `ChatOrigin.spoken`).
Magnus's answer is spoken a sentence at a time as it is written. Speaking
over Magnus stops its voice, and the server stops making it. The thread
shows every turn as text, as before. A spoken turn's context carries one
fact (`run::SPOKEN_TURN`): the person said this aloud, and the reply is
heard sentence by sentence, so formatting, tables and links are not heard.
It says what is true and does not script the reply.

## The voice

Ming-3.0-tts-0.5B (inclusionAI, MIT) in its US_Emma voice. Artificial
Analysis's Speech Arena ranks it at 1180 Elo, the highest open-weights voice
whose licence allows commercial use. Every open model ranked above it
forbids commercial use or caps it. Kokoro, the voice read-aloud used before,
is at 1060.

Measured on Strix Beta's Radeon 8060S (ROCm, gfx1151), streamed, Ming's
first audio comes 0.30 s after a sentence is asked for, and the whole
sentence is made in 0.7 of its playing time. Phonon 31M (arena 1108), the
best-sounding voice measured on the CPU, starts in 0.015 s.

Ming makes one stream at a time in real time; two at once run 1.9× slower.
The service therefore makes one piece at a time. The app asks for the next
sentence only when the last one has all arrived, which takes 0.7 of its
playing time, so playback runs on without gaps. Phonon is the fallback if
the GPU is ever needed for something else: it sounds less natural, but it
needs no GPU.

Speech to text is Whisper large-v3-turbo (MIT) on the same GPU. It takes
1.1 s for 6.4 s of speech and writes it down word for word.

## Where it runs

The production server has no GPU. The voice runs on Strix Beta as its own
user service (`voice/`, installed by `voice/install.sh` at pinned
versions). It is reached over the wired link (10.0.1.11, 0.6 ms). It serves
only the addresses it is given: the production server's, which Strix
Beta's firewall also lets in on port 8790 alone. Text and audio stay on our
own machines. The model's own logs, which print each text spoken, are
turned off.

`[voice] url` in magnus.toml names the service. It replaces `[speech]`
(whisper.cpp on the server) and `[read_aloud]` (Kokoro on the server), and
both of their install scripts are removed. Telegram and Slack voice notes
are written down by the same service.

## Streaming

The voice streams 16-bit mono samples as it makes them (`audio/L16;
rate=44100`). The server passes the stream through as it arrives, holding
one of four slots until it ends. A listener who hangs up stops the voice on
the GPU. In a browser the page reads the response stream. In the desktop
app, whose commands cannot stream an answer, a Tauri channel carries it
(`desktop/src-tauri/src/voice.rs`). One player (`voice-player.js`) plays
each piece straight after the last through Web Audio, for read-aloud and
for voice conversations alike. With no voice on the server (503),
read-aloud uses the system's own voice, as before.

The decoder holds a step back, so its first call gives no sound. Until the
first sound arrives, every step is decoded (`voice/speak.py`). Waiting for
a full chunk instead had put first audio at 0.7 s.
