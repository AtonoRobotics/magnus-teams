"""Magnus's voice: Ming-3.0-tts-0.5B (inclusionAI, MIT) on the GPU.

Chosen on 2026-12-03 as the most natural open voice whose licence allows
commercial use (Artificial Analysis Speech Arena, open weights), measured on
Strix Beta's Radeon 8060S at 0.7x real time with the first audio 0.3 s after
a sentence arrives (decisions/2026-12-03-voice-conversations.md).

Its audio is decoded in chunks as it is made, so a sentence starts playing
while the rest of it is still being made.
"""
import os
import queue
import sys
import threading

import torch

# Where install.sh puts the model's code and weights.
HOME = os.environ.get("MAGNUS_VOICE_HOME", os.path.expanduser("~/.magnus-voice"))
CODE = os.path.join(HOME, "Ming-3.0-tts")
WEIGHTS = os.path.join(HOME, "Ming-3.0-tts-0.5B")
# Its English voices, one of which each person chooses in Settings
# (crates/magnus/src/voice.rs lists the same), and the one asked for when
# a request names none.
VOICES = ("US_Emma", "UK_Charlotte", "UK_George")
DEFAULT_VOICE = "US_Emma"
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
        req = tts_tasks.build_task_generation_kwargs(
            "IP", text=text, controls={"ip": voice}, use_zero_spk_emb=True, cfg=2.0, sigma=0.25, temperature=0.0
        )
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
                    spk_emb=[torch.zeros(1, 192)],
                    instruction=req["instruction"],
                    prompt_latent=None,
                    prompt_text=None,
                    max_decode_steps=1000,
                    cfg=req["cfg"],
                    sigma=req["sigma"],
                    temperature=req["temperature"],
                    use_zero_spk_emb=True,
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
