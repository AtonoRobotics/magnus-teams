"""Magnus's voice service: speech to text, and Magnus's answers spoken.

Run on a machine with a GPU beside the Magnus server (or on the server
itself), and set `[voice] url` in magnus.toml to its address. It keeps both
models loaded, so a sentence is spoken in well under a second.

    POST /speak       {"text": "...", "voice": "US_Emma", "speed": 1.0}  ->
                      speech, in that voice (one of speak.VOICES; US_Emma
                      when none is named) at that pace (pace.SLOWEST to
                      pace.FASTEST; 1.0 when none is named), streamed as it
                      is made:
                      16-bit mono samples at the rate its Content-Type
                      names (audio/L16; rate=...), until the connection closes
    POST /transcribe  audio bytes, any format ffmpeg reads  ->  {"text": "..."}
                      (Content-Language: en, the language it is said in, when known)
    GET  /health      ->  {"ok": true, "voice": ..., "listening": ...}

Only the addresses given with --allow are served: the Magnus server's own.
Text and audio stay on these machines; nothing is sent to anyone else.
`voice/install.sh` installs it as a service.
"""
import argparse
import hmac
import ipaddress
import json
import os
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

import numpy as np

import listen
import pace
import speak

# The most text one request speaks (the server asks a sentence at a time).
MAX_SPEAK_CHARS = 2000
# The largest audio one request writes down (about ten minutes of speech).
MAX_AUDIO_BYTES = 25 * 1024 * 1024
# Maximum seconds a stalled client socket may wait between bytes.
SOCKET_TIMEOUT_SECS = 60


class Voice(BaseHTTPRequestHandler):
    timeout = SOCKET_TIMEOUT_SECS
    allowed: list = []
    token: str = ""
    speaker = None
    listener = None
    # One model call on the GPU at a time each way: concurrent calls only
    # slow each other, and a queue keeps every sentence in order.
    speaking = threading.Lock()
    hearing = threading.Lock()

    def allowed_here(self) -> bool:
        address = ipaddress.ip_address(self.client_address[0])
        if isinstance(address, ipaddress.IPv6Address) and address.ipv4_mapped is not None:
            address = address.ipv4_mapped
        if not any(address in net for net in self.allowed):
            return False
        if self.token:
            auth = self.headers.get("Authorization") or ""
            want = f"Bearer {self.token}"
            if not hmac.compare_digest(auth, want):
                return False
        return True

    def answer(self, status: int, body: bytes, media_type: str = "application/json"):
        self.send_response(status)
        self.send_header("Content-Type", media_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def refuse(self, status: int, why: str):
        self.answer(status, json.dumps({"error": why}).encode())

    def body(self, limit: int) -> bytes | None:
        raw_len = self.headers.get("Content-Length")
        try:
            size = int(raw_len) if raw_len is not None else 0
        except ValueError:
            self.refuse(400, "invalid Content-Length")
            return None
        if size < 0:
            self.refuse(400, "invalid Content-Length")
            return None
        if size > limit:
            self.refuse(413, f"at most {limit} bytes")
            return None
        return self.rfile.read(size)

    def do_GET(self):
        if not self.allowed_here():
            return self.refuse(403, "not an allowed address")
        if self.path != "/health":
            return self.refuse(404, "no such path")
        self.answer(200, json.dumps({"ok": True, "voice": self.speaker.name, "voices": speak.VOICES, "listening": self.listener.name}).encode())

    def do_POST(self):
        if not self.allowed_here():
            return self.refuse(403, "not an allowed address")
        if self.path == "/speak":
            return self.speak()
        if self.path == "/transcribe":
            return self.transcribe((self.headers.get("Content-Language") or "").strip().lower() or None)
        self.refuse(404, "no such path")

    def speak(self):
        raw = self.body(MAX_SPEAK_CHARS * 8)
        if raw is None:
            return
        try:
            asked = json.loads(raw)
        except ValueError:
            return self.refuse(400, "the body is not JSON")
        if not isinstance(asked, dict):
            return self.refuse(400, "the body must be a JSON object")
        text = str(asked.get("text") or "").strip()
        if not text:
            return self.refuse(400, "no text")
        if len(text) > MAX_SPEAK_CHARS:
            return self.refuse(413, f"at most {MAX_SPEAK_CHARS} characters")
        voice = asked.get("voice") or speak.DEFAULT_VOICE
        if voice not in speak.VOICES:
            return self.refuse(400, f"no voice {voice!r}; the voices are {', '.join(speak.VOICES)}")
        speed = asked.get("speed", pace.NORMAL)
        if isinstance(speed, bool) or not isinstance(speed, (int, float)) or not pace.SLOWEST <= speed <= pace.FASTEST:
            return self.refuse(400, f"speed is a number from {pace.SLOWEST} to {pace.FASTEST}")
        # Acquire the GPU lock and pull the first chunk before sending 200 OK
        # so synthesis failures return a real 500 instead of truncated 200 PCM.
        started = time.monotonic()
        sent = 0
        with self.speaking:
            stream = pace.paced(self.speaker.stream(text, voice), float(speed))
            try:
                first = next(stream, None)
            except Exception as e:
                self.log_message("speak failed before first audio: %s", e)
                return self.refuse(500, "speech synthesis failed")
            if first is None:
                return self.refuse(500, "speech synthesis produced no audio")
            self.send_response(200)
            self.send_header("Content-Type", f"audio/L16; rate={self.speaker.rate}; channels=1")
            self.send_header("Connection", "close")
            self.end_headers()
            try:
                self.wfile.write((np.clip(first, -1.0, 1.0) * 32767).astype("<i2").tobytes())
                self.wfile.flush()
                self.log_message("first audio of %d chars in %.2fs", len(text), time.monotonic() - started)
                sent += len(first)
                for samples in stream:
                    self.wfile.write((np.clip(samples, -1.0, 1.0) * 32767).astype("<i2").tobytes())
                    self.wfile.flush()
                    sent += len(samples)
            except (BrokenPipeError, ConnectionResetError):
                self.log_message("stopped after %.1fs of audio: the listener hung up", sent / self.speaker.rate)
                return
        self.log_message("spoke %d chars as %.1fs of audio in %.2fs", len(text), sent / self.speaker.rate, time.monotonic() - started)
        self.close_connection = True

    def transcribe(self, language: str | None = None):
        audio = self.body(MAX_AUDIO_BYTES)
        if audio is None:
            return
        if not audio:
            return self.refuse(400, "no audio")
        try:
            samples = listen.decode(audio)
        except subprocess.TimeoutExpired:
            return self.refuse(504, "audio decode timed out")
        except subprocess.CalledProcessError as e:
            return self.refuse(400, f"could not read the audio: {e.stderr.decode(errors='replace')[-300:]}")
        started = time.monotonic()
        with self.hearing:
            text = self.listener.hear(samples, language)
        self.log_message("heard %.1fs of audio in %.2fs", len(samples) / listen.RATE, time.monotonic() - started)
        self.answer(200, json.dumps({"text": text}).encode())


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--host", required=True, help="the address to answer on, such as 10.0.1.11")
    p.add_argument("--port", type=int, default=8790)
    p.add_argument("--allow", required=True, help="addresses or networks served, comma-separated, such as 10.0.1.2,127.0.0.1")
    p.add_argument("--token", default=os.environ.get("MAGNUS_VOICE_TOKEN", ""), help="optional bearer token required alongside --allow")
    p.add_argument("--listen-model", default=listen.DEFAULT_MODEL)
    a = p.parse_args()
    Voice.allowed = [ipaddress.ip_network(x.strip(), strict=False) for x in a.allow.split(",") if x.strip()]
    Voice.token = a.token
    Voice.speaker = speak.Speaker()
    Voice.listener = listen.Listener(a.listen_model)
    # Warm both, so the first person heard is not the one who waits.
    for voice in speak.VOICES:
        for _ in Voice.speaker.stream("Ready.", voice):
            pass
    Voice.listener.hear(np.zeros(listen.RATE, dtype=np.float32))
    server = ThreadingHTTPServer((a.host, a.port), Voice)
    print(f"voice service on {a.host}:{a.port}: {Voice.speaker.name}, {Voice.listener.name}", flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
