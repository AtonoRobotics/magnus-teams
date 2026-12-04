"""Magnus's voice: Ming-3.0-tts-0.5B (inclusionAI, MIT) on the GPU.

Chosen on 2026-12-03 as the most natural open voice whose licence allows
commercial use (Artificial Analysis Speech Arena, open weights), measured on
Strix Beta's Radeon 8060S at 0.7x real time with the first audio 0.3 s after
a sentence arrives (decisions/2026-12-03-voice-conversations.md).

Its audio is decoded in chunks as it is made, so a sentence starts playing
while the rest of it is still being made.

Besides Ming's own named voices there are voices made for Magnus: each was
designed once from a description with Ming's voice design, and every
sentence is cloned from that recording (`voices/`), so it stays one voice.
"""
import os
import queue
import sys
import threading

import soundfile
import torch

# Where install.sh puts the model's code and weights.
HOME = os.environ.get("MAGNUS_VOICE_HOME", os.path.expanduser("~/.magnus-voice"))
CODE = os.path.join(HOME, "Ming-3.0-tts")
WEIGHTS = os.path.join(HOME, "Ming-3.0-tts-0.5B")
# Ming's English voices, called by name.
NAMED = ("US_Emma", "UK_Charlotte", "UK_George")
# Voices made for Magnus: a recording of each in `voices/` and what it says.
# Designed on 2026-12-03 from "A warm, calm American man in his thirties with
# a clear, friendly, natural conversational voice." and "A cheerful
# Australian woman in her thirties with a bright, clear voice and a natural
# Australian accent."
MADE_SAYS = "Good morning. I went through your inbox and there are two things that need you today."
MADE = ("US_Daniel", "AU_Olivia")
MADE_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "voices")
# The voices a person chooses from in Settings (crates/magnus/src/voice.rs
# lists the same), and the one asked for when a request names none.
VOICES = NAMED + MADE
DEFAULT_VOICE = "US_Emma"
# Encoding a recording draws noise; a fixed draw keeps a voice the same
# from one start of the service to the next.
MADE_SEED = 0
# Steps the model makes before the first chunk is decoded (about 0.3 s of audio).
FIRST_CHUNK_STEPS = 4
# Steps decoded together after the first chunk.
CHUNK_STEPS = 8
# The longest text the model takes at once; longer text is split by it.
FRAGMENT_WORDS = 24

sys.path.insert(0, CODE)
# The default BLAS left the small matrix products 2-4x slower on gfx1151.
if torch.cuda.is_available():
    torch.backends.cuda.preferred_blas_library("hipblaslt")

from ming_tts import MingTTS  # noqa: E402
import tts_tasks  # noqa: E402


class Speaker:
    def __init__(self):
        device = "cuda:0" if torch.cuda.is_available() else "cpu"
        self.tts = MingTTS(WEIGHTS, device=device)
        self.rate = int(self.tts.sample_rate)
        self.name = f"Ming-3.0-tts-0.5B on {device}"
        self.made = {voice: self._prepare(voice) for voice in MADE}

    @torch.inference_mode()
    def _prepare(self, voice: str):
        """A made voice's recording as the model takes it: its latents and its
        speaker embedding, encoded once."""
        path = os.path.join(MADE_DIR, f"{voice}.wav")
        samples, rate = soundfile.read(path, dtype="float32", always_2d=True)
        if rate != self.rate:
            raise ValueError(f"{path} is at {rate} Hz, not the voice's {self.rate}")
        torch.manual_seed(MADE_SEED)
        # The model's own loader needs torchcodec; this is the same encoding
        # it gives a recording it made itself.
        latent, spk_emb = self.tts._prepare_generated_prompt(torch.from_numpy(samples.mean(axis=1)))
        return path, latent, spk_emb

    def stream(self, text: str, voice: str = DEFAULT_VOICE):
        """`text` spoken in `voice` (one of `VOICES`), as float samples (mono,
        `self.rate`) in chunks as they are made. Closing it early stops the
        making."""
        chunks: queue.Queue = queue.Queue()
        stop = threading.Event()

        def make():
            try:
                self._make(text, voice, chunks.put, stop)
            except Exception as e:  # handed to the reader, which raises it
                chunks.put(e)
            finally:
                chunks.put(None)

        # The model runs as a plain call on its own thread: run inside this
        # generator, its streamed decoder failed with mixed dtypes.
        worker = threading.Thread(target=make, daemon=True)
        worker.start()
        try:
            while (chunk := chunks.get()) is not None:
                if isinstance(chunk, Exception):
                    raise chunk
                yield chunk
        finally:
            stop.set()
            worker.join()

    @torch.inference_mode()
    def _make(self, text: str, voice: str, put, stop: threading.Event):
        m = self.tts.model
        if voice in self.made:
            path, latent, spk_emb = self.made[voice]
            req = tts_tasks.build_task_generation_kwargs(
                "TTS", text=text, prompt_wav_path=path, prompt_text=MADE_SAYS, use_spk_emb=True, cfg=2.0, sigma=0.25, temperature=0.0
            )
            said, zero = MADE_SAYS, False
        else:
            req = tts_tasks.build_task_generation_kwargs(
                "IP", text=text, controls={"ip": voice}, use_zero_spk_emb=True, cfg=2.0, sigma=0.25, temperature=0.0
            )
            latent, spk_emb, said, zero = None, [torch.zeros(1, 192)], None, True
        cuda = torch.cuda.is_available()

        def decode(pending, past, state, last):
            wav, state, past = m.audio.decode(torch.cat(pending, 1), past_key_values=past, use_cache=True, stream_state=state, last_chunk=last)
            samples = wav.float().cpu().reshape(-1).numpy()
            if samples.size:
                put(samples)
            return past, state, samples.size > 0

        for fragment in self.tts.prepare_text(req["text"], req["taskname"], req["text_language"], FRAGMENT_WORDS):
            past, state, pending, steps, first = None, (None, None, None), [], 0, True
            with torch.autocast(device_type="cuda" if cuda else "cpu", dtype=torch.bfloat16, enabled=cuda):
                for latent, done in m.sample(
                    prompt=req["prompt"],
                    text=fragment,
                    spk_emb=[e.clone() for e in spk_emb],
                    instruction=req["instruction"],
                    prompt_latent=latent,
                    prompt_text=said,
                    max_decode_steps=1000,
                    cfg=req["cfg"],
                    sigma=req["sigma"],
                    temperature=req["temperature"],
                    use_zero_spk_emb=zero,
                ):
                    if stop.is_set():
                        return
                    pending.append(latent)
                    steps += 1
                    # Until the first sound, every step is decoded: the
                    # decoder holds a step back, so its first call gives none.
                    if done or len(pending) >= CHUNK_STEPS or (first and steps >= FIRST_CHUNK_STEPS):
                        past, state, sounded = decode(pending, past, state, done)
                        pending, first = [], first and not sounded
                if pending:
                    decode(pending, past, state, True)
