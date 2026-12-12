"""Unit tests for voice/server.py input validation, auth, and pre-200 error handling."""
import http.client
import ipaddress
import json
import sys
import threading
import types
import unittest
from http.server import ThreadingHTTPServer
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

# Stub GPU-only modules so tests run in plain Python without torch/numpy.
fake_np = types.ModuleType("numpy")
fake_np.clip = lambda x, lo, hi: x
sys.modules["numpy"] = fake_np

fake_listen = types.ModuleType("listen")
fake_listen.DEFAULT_MODEL = "fake"
fake_listen.RATE = 16000
fake_listen.decode = lambda audio: [0.0]
sys.modules["listen"] = fake_listen

fake_pace = types.ModuleType("pace")
fake_pace.SLOWEST = 0.75
fake_pace.FASTEST = 1.3
fake_pace.NORMAL = 1.0
fake_pace.paced = lambda chunks, speed: chunks
sys.modules["pace"] = fake_pace

fake_speak = types.ModuleType("speak")
fake_speak.VOICES = ("US_Emma",)
fake_speak.DEFAULT_VOICE = "US_Emma"
sys.modules["speak"] = fake_speak

import server  # noqa: E402


class FakeChunk:
    def __init__(self, n=4):
        self._n = n

    def __mul__(self, _other):
        return self

    def astype(self, _dtype):
        return self

    def tobytes(self):
        return b"\x00\x00" * self._n

    def __len__(self):
        return self._n


class FakeSpeaker:
    name = "fake"
    rate = 24000
    fail = False

    def stream(self, _text, _voice):
        if self.fail:
            raise RuntimeError("CUDA OOM")
        yield FakeChunk(4)


class FakeListener:
    name = "fake"

    def hear(self, _samples, language=None):
        return f"hello {language}" if language else "hello"


class VoiceServerTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        server.Voice.allowed = [ipaddress.ip_network("127.0.0.1/32")]
        server.Voice.token = ""
        server.Voice.speaker = FakeSpeaker()
        server.Voice.listener = FakeListener()
        cls.httpd = ThreadingHTTPServer(("127.0.0.1", 0), server.Voice)
        cls.port = cls.httpd.server_address[1]
        cls.thread = threading.Thread(target=cls.httpd.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls):
        cls.httpd.shutdown()
        cls.httpd.server_close()

    def setUp(self):
        server.Voice.token = ""
        server.Voice.speaker.fail = False

    def req(self, method, path, body=b"", headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            conn.request(method, path, body=body, headers=headers or {})
            resp = conn.getresponse()
            return resp.status, resp.read()
        finally:
            conn.close()

    def test_rejects_negative_and_malformed_content_length(self):
        for bad in ("-1", "not-a-number"):
            st, _ = self.req("POST", "/transcribe", body=b"", headers={"Content-Length": bad})
            self.assertEqual(st, 400, f"Content-Length={bad!r} should return 400")

    def test_speak_returns_500_when_synthesis_fails_before_first_audio(self):
        server.Voice.speaker.fail = True
        payload = json.dumps({"text": "hello", "voice": "US_Emma"}).encode()
        st, body = self.req("POST", "/speak", body=payload, headers={"Content-Length": str(len(payload))})
        self.assertEqual(st, 500, f"expected 500 on synthesis error, got {st}: {body!r}")

    def test_optional_bearer_token_is_enforced_when_configured(self):
        server.Voice.token = "secret-xyz"
        st, _ = self.req("GET", "/health")
        self.assertEqual(st, 403)
        st, _ = self.req("GET", "/health", headers={"Authorization": "Bearer wrong"})
        self.assertEqual(st, 403)
        st, _ = self.req("GET", "/health", headers={"Authorization": "Bearer secret-xyz"})
        self.assertEqual(st, 200)

    def test_the_language_said_in_reaches_whisper(self):
        status, body = self.req("POST", "/transcribe", body=b"audio", headers={"Content-Language": "en"})
        self.assertEqual(status, 200)
        self.assertEqual(json.loads(body)["text"], "hello en")
        status, body = self.req("POST", "/transcribe", body=b"audio")
        self.assertEqual(json.loads(body)["text"], "hello")
        src = (Path(__file__).resolve().parent / "listen.py").read_text()
        self.assertIn('kwargs["language"] = language', src)
        self.assertIn('"task": "transcribe"', src)

    def test_listen_py_caps_ffmpeg_duration_and_timeout(self):
        src = (Path(__file__).resolve().parent / "listen.py").read_text()
        self.assertIn('"-t", str(MAX_DECODE_SECS)', src)
        self.assertIn("timeout=FFMPEG_TIMEOUT_SECS", src)

    def test_speak_rejects_non_object_json(self):
        for payload in (b"[]", b'"hi"', b"123", b"null"):
            st, _ = self.req("POST", "/speak", body=payload, headers={"Content-Length": str(len(payload))})
            self.assertEqual(st, 400, f"payload {payload!r} should return 400")

    def test_ipv4_mapped_ipv6_client_matches_ipv4_allowlist(self):
        handler = server.Voice.__new__(server.Voice)
        handler.headers = {}
        handler.client_address = ("::ffff:127.0.0.1", 12345)
        self.assertTrue(handler.allowed_here())
        handler.client_address = ("::ffff:10.0.0.9", 12345)
        self.assertFalse(handler.allowed_here())

    def test_handler_sets_socket_timeout(self):
        self.assertEqual(server.Voice.timeout, server.SOCKET_TIMEOUT_SECS)
        self.assertGreater(server.Voice.timeout, 0)


if __name__ == "__main__":
    unittest.main()
