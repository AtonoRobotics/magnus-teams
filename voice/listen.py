"""Speech to text for the voice service: Whisper large-v3-turbo on the GPU."""
import subprocess

import numpy as np
import torch
from transformers import AutoModelForSpeechSeq2Seq, AutoProcessor, pipeline
from transformers.models.whisper.tokenization_whisper import LANGUAGES

DEFAULT_MODEL = "openai/whisper-large-v3-turbo"
# Whisper hears 16 kHz mono.
RATE = 16000
# At most ten minutes decoded per request (prevents compressed silence bombs).
MAX_DECODE_SECS = 600
FFMPEG_TIMEOUT_SECS = 30


def decode(audio: bytes) -> np.ndarray:
    """Any audio ffmpeg reads, as 16 kHz mono float samples."""
    out = subprocess.run(
        ["ffmpeg", "-loglevel", "error", "-i", "-", "-t", str(MAX_DECODE_SECS), "-f", "f32le", "-ar", str(RATE), "-ac", "1", "-"],
        input=audio,
        capture_output=True,
        check=True,
        timeout=FFMPEG_TIMEOUT_SECS,
    )
    return np.frombuffer(out.stdout, dtype=np.float32).copy()


class Listener:
    def __init__(self, model: str):
        device = "cuda" if torch.cuda.is_available() else "cpu"
        dtype = torch.float16 if device == "cuda" else torch.float32
        m = AutoModelForSpeechSeq2Seq.from_pretrained(model, torch_dtype=dtype, low_cpu_mem_usage=True).to(device)
        processor = AutoProcessor.from_pretrained(model)
        self.pipe = pipeline(
            "automatic-speech-recognition",
            model=m,
            tokenizer=processor.tokenizer,
            feature_extractor=processor.feature_extractor,
            torch_dtype=dtype,
            device=device,
        )
        self.name = f"{model} on {device}"

    def hear(self, samples: np.ndarray, language: str | None = None) -> str:
        """The words in `samples`, written down as said (never translated).
        Told the `language` (Whisper's name for it, such as "en"), Whisper
        does not guess it: on a short turn its guess was often wrong, and
        the words came out in another language or as other words."""
        if not len(samples):
            return ""
        kwargs = {"task": "transcribe"}
        if language in LANGUAGES:
            kwargs["language"] = language
        out = self.pipe({"raw": samples, "sampling_rate": RATE}, return_timestamps=len(samples) > 30 * RATE, generate_kwargs=kwargs)
        return " ".join(str(out.get("text") or "").split())
