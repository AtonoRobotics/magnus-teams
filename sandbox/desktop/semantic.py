#!/usr/bin/env python3
"""Semantic UI tree extraction and safe desktop actions for Magnus guest VMs.

Reads a JSON request from stdin and writes a single JSON response to stdout.
Uses AT-SPI2 (desktop widgets) and loopback-only Chrome DevTools Protocol
(127.0.0.1) with mandatory secret redaction and shell=False subprocess calls.
"""

from __future__ import annotations

import base64
import hashlib
import json
import os
import re
import socket
import struct
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from typing import Any

FOREGROUND_DISPLAY_NUM = 0
VIRTUAL_DISPLAY_MIN = 10
VIRTUAL_DISPLAY_MAX = 25
CDP_BASE_PORT = 9222
DEFAULT_MAX_NODES = 200
HARD_MAX_NODES = 500
MAX_TEXT_BYTES = 256
MAX_INPUT_TEXT_BYTES = 4096
MAX_NODE_REF_BYTES = 160
MAX_KEYS_BYTES = 64
SUBPROCESS_TIMEOUT_SECONDS = 5
CDP_TIMEOUT_SECONDS = 2.0
REDACTED_PLACEHOLDER = "[REDACTED]"

ALLOWED_ACTIONS = frozenset({"click", "focus", "set_value", "select", "press_key"})
_NODE_REF_RE = re.compile(r"^(?:atspi|cdp):[A-Za-z0-9:._-]{1,150}$")
_KEYS_RE = re.compile(r"^[A-Za-z0-9_]+(?:\+[A-Za-z0-9_]+){0,5}$")
_RUN_DISPLAY_STATE_TEMPLATE = "/tmp/magnus-desktop-{num}"

_SENSITIVE_LABEL_WORDS = (
    "password",
    "passcode",
    "passphrase",
    "otp",
    "one-time code",
    "one time code",
    "2fa",
    "mfa",
    "totp",
    "verification code",
    "security code",
    "cvv",
    "cvc",
    "ssn",
    "social security",
    "api key",
    "apikey",
    "api_key",
    "access token",
    "refresh token",
    "auth token",
    "client secret",
    "private key",
    "recovery key",
    "seed phrase",
    "secret key",
)

_TOKEN_RE = re.compile(
    r"(?:"
    r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*"
    r"|eyJ[A-Za-z0-9_-]{6,}\.eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}"
    r"|(?:sk-proj-|sk-ant-|sk-live-|sk_test_|sk-|AIza|ghp_|gho_|ghu_|ghs_|ghr_|github_pat_|xox[bpoars]-|glpat-|npm_|pypi-)[A-Za-z0-9_./+=-]{12,}"
    r"|(?:AKIA|ASIA)[A-Za-z0-9]{12,}"
    r")"
)
_BEARER_RE = re.compile(r"\bbearer\s+[A-Za-z0-9_./+=-]{8,}", re.IGNORECASE)
_KV_SECRET_RE = re.compile(
    r"\b(authorization|access_token|refresh_token|auth_token|client_secret|private_key|secret_key|api_key|apikey|passphrase|passcode|password|passwd|secret|token|otp|cvv)\b"
    r"(\s*[\"']?\s*[:=]\s*[\"']?)([^\"'\s&,;)}\]]+)",
    re.IGNORECASE,
)
_OTP_DIGITS_RE = re.compile(r"\b\d{4,8}\b")


def parse_display(display: str) -> int:
    if not isinstance(display, str):
        raise ValueError("display must be a string")
    trimmed = display.strip()
    if not trimmed.startswith(":"):
        raise ValueError(f"invalid display {display!r}: must start with ':'")
    rest = trimmed[1:]
    if not rest.isdigit() or len(rest) > 2:
        raise ValueError(f"invalid display {display!r}")
    num = int(rest)
    if num == FOREGROUND_DISPLAY_NUM or VIRTUAL_DISPLAY_MIN <= num <= VIRTUAL_DISPLAY_MAX:
        return num
    raise ValueError(
        f"invalid display {display!r}: allowed :0 or :{VIRTUAL_DISPLAY_MIN}..:{VIRTUAL_DISPLAY_MAX}"
    )


def cdp_port_for_display(display_num: int) -> int:
    if display_num == FOREGROUND_DISPLAY_NUM or VIRTUAL_DISPLAY_MIN <= display_num <= VIRTUAL_DISPLAY_MAX:
        return CDP_BASE_PORT + display_num
    raise ValueError(f"display :{display_num} out of bounds")


def validate_node_ref(node_ref: str) -> str:
    if not isinstance(node_ref, str) or not node_ref or len(node_ref) > MAX_NODE_REF_BYTES:
        raise ValueError("invalid node_ref length")
    if ".." in node_ref or not _NODE_REF_RE.match(node_ref):
        raise ValueError("invalid node_ref syntax")
    return node_ref


def validate_keys(keys: str) -> str:
    if not isinstance(keys, str) or not keys or len(keys) > MAX_KEYS_BYTES:
        raise ValueError("invalid keys length")
    if not _KEYS_RE.match(keys):
        raise ValueError("invalid keys syntax")
    return keys


def display_env(display_num: int) -> dict[str, str]:
    env = dict(os.environ)
    env["DISPLAY"] = f":{display_num}"
    if display_num == FOREGROUND_DISPLAY_NUM:
        bus_sock = "/tmp/magnus-desktop/bus"
    else:
        bus_sock = os.path.join(_RUN_DISPLAY_STATE_TEMPLATE.format(num=display_num), "bus")
    if os.path.exists(bus_sock):
        env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={bus_sock}"
    return env


def cap_text(value: str) -> str:
    encoded = value.encode("utf-8", errors="replace")
    if len(encoded) <= MAX_TEXT_BYTES:
        return value
    budget = MAX_TEXT_BYTES - 3
    cut = encoded[:budget].decode("utf-8", errors="ignore")
    return cut + "…"


def redact_secret_text(value: str) -> str:
    if not value:
        return value
    scrubbed = _TOKEN_RE.sub(REDACTED_PLACEHOLDER, value)
    scrubbed = _BEARER_RE.sub(f"Bearer {REDACTED_PLACEHOLDER}", scrubbed)

    def _kv_sub(match: re.Match[str]) -> str:
        raw_val = match.group(3)
        if raw_val.lower() in {"null", "true", "false"}:
            return match.group(0)
        return f"{match.group(1)}{match.group(2)}{REDACTED_PLACEHOLDER}"

    scrubbed = _KV_SECRET_RE.sub(_kv_sub, scrubbed)
    return scrubbed


def _contains_word(haystack_lower: str, phrase: str) -> bool:
    idx = haystack_lower.find(phrase)
    while idx != -1:
        before_ok = idx == 0 or not haystack_lower[idx - 1].isalnum()
        after_idx = idx + len(phrase)
        after_ok = after_idx == len(haystack_lower) or not haystack_lower[after_idx].isalnum()
        if before_ok and after_ok:
            return True
        idx = haystack_lower.find(phrase, idx + 1)
    return False


def is_sensitive_node(node: dict[str, Any]) -> bool:
    if node.get("is_password") is True:
        return True
    if str(node.get("input_type", "")).lower() == "password":
        return True
    role = str(node.get("role", "")).lower()
    if "password" in role:
        return True
    is_input_role = any(k in role for k in ("text", "entry", "input", "edit", "password"))
    for key in ("name", "label", "placeholder", "description"):
        val = node.get(key)
        if not isinstance(val, str) or not val:
            continue
        low = val.lower()
        if any(_contains_word(low, w) for w in _SENSITIVE_LABEL_WORDS):
            return True
        if any(_contains_word(low, p) for p in ("pin code", "pin number", "enter pin", "security pin")):
            return True
        if is_input_role and _contains_word(low, "pin"):
            return True
    return False


def _contains_otp_digits(text: str) -> bool:
    low = text.lower()
    if not any(k in low for k in ("otp", "verification code", "one-time", "security code", "2fa", "passcode")):
        return False
    return bool(_OTP_DIGITS_RE.search(text))


def redact_and_cap_tree(payload: dict[str, Any], max_nodes: int) -> dict[str, Any]:
    cap = max(1, min(int(max_nodes), HARD_MAX_NODES))
    raw_nodes = payload.get("nodes")
    if not isinstance(raw_nodes, list):
        raw_nodes = []
    total_nodes = len(raw_nodes)
    truncated = total_nodes > cap
    nodes = [dict(n) for n in raw_nodes[:cap] if isinstance(n, dict)]
    any_redacted = False

    for node in nodes:
        sensitive = is_sensitive_node(node)
        raw_val = node.get("value") if isinstance(node.get("value"), str) else ""
        raw_name = node.get("name") if isinstance(node.get("name"), str) else ""

        for field in ("value", "text", "description", "name", "label", "placeholder", "url"):
            val = node.get(field)
            if not isinstance(val, str) or not val:
                continue
            force = (
                (sensitive and field in ("value", "text", "description"))
                or (sensitive and field == "name" and bool(raw_val) and raw_name == raw_val)
                or _contains_otp_digits(val)
            )
            cleaned = REDACTED_PLACEHOLDER if force else cap_text(redact_secret_text(val))
            if cleaned != val:
                any_redacted = True
            node[field] = cleaned
        if sensitive or node.get("value") == REDACTED_PLACEHOLDER:
            node["redacted"] = True

    out = dict(payload)
    out["nodes"] = nodes
    out["total_nodes"] = total_nodes
    if truncated:
        out["truncated"] = True
    if isinstance(out.get("title"), str):
        cleaned_title = cap_text(redact_secret_text(out["title"]))
        if cleaned_title != out["title"]:
            any_redacted = True
        out["title"] = cleaned_title
    out["redacted_fields_present"] = any_redacted
    return out


class LoopbackCdpClient:
    """Minimal RFC 6455 WebSocket CDP client restricted strictly to 127.0.0.1."""

    def __init__(self, port: int, target_path: str, timeout: float = CDP_TIMEOUT_SECONDS) -> None:
        if not (1024 <= port <= 65535):
            raise ValueError("CDP port out of unprivileged range")
        self.port = port
        self.target_path = target_path
        self.timeout = timeout
        self._sock: socket.socket | None = None
        self._rx_buf = bytearray()
        self._msg_id = 0

    def __enter__(self) -> LoopbackCdpClient:
        self._sock = socket.create_connection(("127.0.0.1", self.port), timeout=self.timeout)
        self._sock.settimeout(self.timeout)
        self._rx_buf.clear()
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        req = (
            f"GET {self.target_path} HTTP/1.1\r\n"
            f"Host: 127.0.0.1:{self.port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        ).encode("ascii")
        self._sock.sendall(req)
        buf = bytearray()
        while b"\r\n\r\n" not in buf:
            chunk = self._sock.recv(4096)
            if not chunk:
                raise ConnectionError("CDP handshake closed prematurely")
            buf.extend(chunk)
            if len(buf) > 16384:
                raise ConnectionError("CDP handshake headers too large")
        hdr_bytes, after_hdr = bytes(buf).split(b"\r\n\r\n", 1)
        if after_hdr:
            self._rx_buf.extend(after_hdr)
        header = hdr_bytes.decode("latin-1")
        if "101 " not in header.splitlines()[0]:
            raise ConnectionError(f"CDP handshake rejected: {header.splitlines()[0]}")
        expected = base64.b64encode(
            hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
        ).decode("ascii")
        if expected not in header:
            raise ConnectionError("CDP WebSocket accept digest mismatch")
        return self

    def __exit__(self, *_args: Any) -> None:
        if self._sock is not None:
            try:
                self._sock.close()
            except OSError:
                pass
            self._sock = None

    def _send_text(self, payload: str) -> None:
        assert self._sock is not None
        data = payload.encode("utf-8")
        mask = os.urandom(4)
        header = bytearray([0x81])
        length = len(data)
        if length < 126:
            header.append(0x80 | length)
        elif length < 65536:
            header.append(0x80 | 126)
            header.extend(struct.pack("!H", length))
        else:
            header.append(0x80 | 127)
            header.extend(struct.pack("!Q", length))
        header.extend(mask)
        masked = bytes(b ^ mask[i % 4] for i, b in enumerate(data))
        self._sock.sendall(bytes(header) + masked)

    def _recv_exact(self, n: int) -> bytes:
        assert self._sock is not None
        chunks = bytearray()
        if self._rx_buf:
            take = min(n, len(self._rx_buf))
            chunks.extend(self._rx_buf[:take])
            del self._rx_buf[:take]
        while len(chunks) < n:
            part = self._sock.recv(n - len(chunks))
            if not part:
                raise ConnectionError("CDP connection closed during frame read")
            chunks.extend(part)
        return bytes(chunks)

    def _recv_text(self) -> str:
        assembled = bytearray()
        reading_text = False
        while True:
            b1, b2 = self._recv_exact(2)
            fin = (b1 & 0x80) != 0
            opcode = b1 & 0x0F
            masked = (b2 & 0x80) != 0
            length = b2 & 0x7F
            if length == 126:
                length = struct.unpack("!H", self._recv_exact(2))[0]
            elif length == 127:
                length = struct.unpack("!Q", self._recv_exact(8))[0]
            if length > 4 * 1024 * 1024:
                raise ValueError("CDP frame too large")
            mask_key = self._recv_exact(4) if masked else b""
            payload = self._recv_exact(length) if length else b""
            if masked:
                payload = bytes(b ^ mask_key[i % 4] for i, b in enumerate(payload))
            if opcode == 0x8:
                raise ConnectionError("CDP socket closed")
            if opcode in (0x9, 0xA):
                continue
            if opcode == 0x1:
                assembled = bytearray(payload)
                reading_text = True
            elif opcode == 0x0 and reading_text:
                if len(assembled) + len(payload) > 4 * 1024 * 1024:
                    raise ValueError("CDP fragmented message too large")
                assembled.extend(payload)
            else:
                continue
            if fin and reading_text:
                return assembled.decode("utf-8", errors="replace")

    def call(self, method: str, params: dict[str, Any] | None = None) -> dict[str, Any]:
        self._msg_id += 1
        req_id = self._msg_id
        self._send_text(json.dumps({"id": req_id, "method": method, "params": params or {}}))
        while True:
            msg = json.loads(self._recv_text())
            if msg.get("id") == req_id:
                if "error" in msg:
                    raise RuntimeError(f"CDP error in {method}: {msg['error']}")
                return msg.get("result", {})


def _cdp_list_targets(port: int) -> list[dict[str, Any]]:
    url = f"http://127.0.0.1:{port}/json/list"
    req = urllib.request.Request(url, method="GET")
    with urllib.request.urlopen(req, timeout=CDP_TIMEOUT_SECONDS) as resp:
        data = json.loads(resp.read(1024 * 1024).decode("utf-8", errors="replace"))
    return [t for t in data if isinstance(t, dict) and t.get("type") == "page"]


def _cdp_ws_path(target: dict[str, Any], port: int) -> str | None:
    ws_url = target.get("webSocketDebuggerUrl")
    if not isinstance(ws_url, str):
        return None
    parsed = urllib.parse.urlparse(ws_url)
    if parsed.hostname not in ("127.0.0.1", "localhost"):
        return None
    if parsed.port is not None and parsed.port != port:
        return None
    path = parsed.path or "/"
    if parsed.query:
        path = f"{path}?{parsed.query}"
    return path


_CDP_COLLECT_JS = """(() => {
  const MAX = %d;
  const sel = 'a,button,input,textarea,select,[role=button],[role=link],[role=textbox],[role=menuitem],[role=tab],[role=checkbox],[role=radio],h1,h2,h3';
  const els = Array.from(document.querySelectorAll(sel));
  const out = [];
  for (let i = 0; i < els.length && out.length < MAX; i++) {
    const el = els[i];
    const r = el.getBoundingClientRect();
    if (r.width === 0 && r.height === 0) continue;
    const style = window.getComputedStyle(el);
    if (style.visibility === 'hidden' || style.display === 'none') continue;
    el.setAttribute('data-magnus-id', String(i));
    const tag = (el.tagName || '').toLowerCase();
    const inputType = (el.getAttribute('type') || '').toLowerCase();
    const isPassword = tag === 'input' && inputType === 'password';
    let labelText = '';
    if (el.id) {
      const lbl = document.querySelector('label[for="' + CSS.escape(el.id) + '"]');
      if (lbl) labelText = (lbl.innerText || '').trim();
    }
    if (!labelText) labelText = (el.getAttribute('aria-label') || '').trim();
    const rawVal = isPassword ? '[REDACTED]' : (typeof el.value === 'string' ? el.value : '');
    out.push({
      ref: 'cdp:0:' + i,
      source: 'cdp',
      role: (el.getAttribute('role') || tag || 'element').toLowerCase(),
      input_type: inputType || undefined,
      is_password: isPassword || undefined,
      name: (el.getAttribute('name') || el.getAttribute('aria-label') || (tag === 'a' || tag === 'button' ? (el.innerText || '').trim() : '') || ''),
      label: labelText,
      text: isPassword ? '[REDACTED]' : ((el.innerText || '').trim().slice(0, 256)),
      value: rawVal.slice(0, 256),
      placeholder: el.getAttribute('placeholder') || '',
      bounds: [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)],
    });
  }
  return { title: document.title || '', url: location.origin + location.pathname, nodes: out };
})()"""


def _collect_cdp_tree(port: int, limit: int) -> tuple[bool, str | None, list[dict[str, Any]]]:
    try:
        targets = _cdp_list_targets(port)
    except (OSError, urllib.error.URLError, ValueError):
        return False, None, []
    if not targets:
        return True, None, []
    target = targets[0]
    ws_path = _cdp_ws_path(target, port)
    if not ws_path:
        return False, None, []
    try:
        with LoopbackCdpClient(port, ws_path) as cdp:
            res = cdp.call(
                "Runtime.evaluate",
                {"expression": _CDP_COLLECT_JS % limit, "returnByValue": True},
            )
        val = res.get("result", {}).get("value") or {}
        title = val.get("title") if isinstance(val.get("title"), str) else None
        nodes = val.get("nodes") if isinstance(val.get("nodes"), list) else []
        return True, title, [n for n in nodes if isinstance(n, dict)]
    except Exception:
        return False, None, []


def _collect_atspi_tree(display_num: int, limit: int) -> tuple[bool, list[dict[str, Any]]]:
    env = display_env(display_num)
    for k, v in env.items():
        if k in ("DISPLAY", "DBUS_SESSION_BUS_ADDRESS"):
            os.environ[k] = v
    try:
        import pyatspi  # type: ignore
    except Exception:
        return False, []

    nodes: list[dict[str, Any]] = []
    try:
        desktop = pyatspi.Registry.getDesktop(0)
        for app_idx, app in enumerate(desktop):
            if app is None or len(nodes) >= limit:
                break
            stack: list[tuple[Any, str]] = [(app, str(app_idx))]
            while stack and len(nodes) < limit:
                acc, path = stack.pop(0)
                if acc is None:
                    continue
                try:
                    role_name = str(acc.getRoleName() or "").lower()
                    name = str(acc.name or "")
                    text_val = ""
                    try:
                        ti = acc.queryText()
                        text_val = ti.getText(0, min(ti.characterCount, MAX_TEXT_BYTES))
                    except Exception:
                        pass
                    val_str = ""
                    try:
                        vi = acc.queryValue()
                        val_str = str(vi.currentValue)
                    except Exception:
                        pass
                    if role_name == "password text" or role_name == "password-text":
                        text_val = REDACTED_PLACEHOLDER
                        val_str = REDACTED_PLACEHOLDER
                    if name or text_val or role_name in (
                        "push button",
                        "text",
                        "password text",
                        "check box",
                        "radio button",
                        "menu item",
                        "combo box",
                        "frame",
                    ):
                        nodes.append(
                            {
                                "ref": f"atspi:{path}",
                                "source": "atspi",
                                "role": role_name.replace(" ", "-"),
                                "name": name,
                                "text": text_val,
                                "value": val_str or text_val,
                                "is_password": role_name in ("password text", "password-text"),
                            }
                        )
                    child_count = min(acc.childCount, 40)
                    for ci in range(child_count):
                        try:
                            child = acc.getChildAtIndex(ci)
                            if child is not None:
                                stack.append((child, f"{path}.{ci}"))
                        except Exception:
                            continue
                except Exception:
                    continue
        return True, nodes
    except Exception:
        return False, nodes


def _resolve_atspi_node(display_num: int, node_ref: str) -> Any:
    env = display_env(display_num)
    for k, v in env.items():
        if k in ("DISPLAY", "DBUS_SESSION_BUS_ADDRESS"):
            os.environ[k] = v
    import pyatspi  # type: ignore

    body = node_ref.split(":", 1)[1]
    indices = [int(part) for part in body.split(".")]
    desktop = pyatspi.Registry.getDesktop(0)
    cur = desktop.getChildAtIndex(indices[0])
    for idx in indices[1:]:
        if cur is None:
            raise LookupError(f"AT-SPI path {node_ref} vanished")
        cur = cur.getChildAtIndex(idx)
    if cur is None:
        raise LookupError(f"AT-SPI node {node_ref} not found")
    return cur


def _run_xdotool(display_num: int, args: list[str]) -> None:
    res = subprocess.run(
        ["xdotool", *args],
        env=display_env(display_num),
        shell=False,
        capture_output=True,
        text=True,
        timeout=SUBPROCESS_TIMEOUT_SECONDS,
        check=False,
    )
    if res.returncode != 0:
        detail = res.stderr.strip() or res.stdout.strip() or f"exit {res.returncode}"
        raise RuntimeError(f"xdotool failed: {detail}")


def _act_cdp(port: int, action: str, node_ref: str, text: str | None) -> dict[str, Any]:
    elem_id = node_ref.rsplit(":", 1)[-1]
    if not elem_id.isdigit():
        raise ValueError(f"invalid cdp node_ref {node_ref!r}")
    targets = _cdp_list_targets(port)
    if not targets:
        raise RuntimeError("no CDP page targets active")
    ws_path = _cdp_ws_path(targets[0], port)
    if not ws_path:
        raise RuntimeError("CDP target is not loopback")
    js_action = f"""(() => {{
      const targetId = {json.dumps(elem_id)};
      const el = document.querySelector('[data-magnus-id="' + targetId + '"]');
      if (!el) return {{ ok: false, error: 'cdp element not found' }};
      const act = {json.dumps(action)};
      if (act === 'focus') {{
        el.focus();
        return {{ ok: true, action: 'focus' }};
      }}
      if (act === 'click') {{
        el.scrollIntoView({{ block: 'center', inline: 'center' }});
        el.focus();
        el.click();
        return {{ ok: true, action: 'click' }};
      }}
      if (act === 'select') {{
        el.focus();
        const wanted = {json.dumps(text or "")};
        if (el.tagName && el.tagName.toLowerCase() === 'select' && el.options) {{
          const match = Array.from(el.options).find(o => o.value === wanted || (o.text || '').trim() === wanted);
          if (!match) return {{ ok: false, error: 'select option not found' }};
          el.value = match.value;
        }} else {{
          el.value = wanted;
        }}
        el.dispatchEvent(new Event('input', {{ bubbles: true }}));
        el.dispatchEvent(new Event('change', {{ bubbles: true }}));
        return {{ ok: true, action: 'select' }};
      }}
      if (act === 'set_value') {{
        el.focus();
        el.value = {json.dumps(text or "")};
        el.dispatchEvent(new Event('input', {{ bubbles: true }}));
        el.dispatchEvent(new Event('change', {{ bubbles: true }}));
        return {{ ok: true, action: 'set_value' }};
      }}
      return {{ ok: false, error: 'unsupported action' }};
    }})()"""
    with LoopbackCdpClient(port, ws_path) as cdp:
        res = cdp.call("Runtime.evaluate", {"expression": js_action, "returnByValue": True})
    val = res.get("result", {}).get("value")
    if isinstance(val, dict):
        return val
    return {"ok": False, "error": "unexpected CDP action reply"}


def _act_atspi(display_num: int, action: str, node_ref: str, text: str | None) -> dict[str, Any]:
    node = _resolve_atspi_node(display_num, node_ref)
    if action == "focus":
        comp = node.queryComponent()
        if not comp.grabFocus():
            raise RuntimeError("AT-SPI grabFocus returned false")
        return {"ok": True, "action": "focus"}
    if action == "click":
        try:
            act_iface = node.queryAction()
            if act_iface.nActions > 0 and act_iface.doAction(0):
                return {"ok": True, "action": "click"}
        except Exception:
            pass
        comp = node.queryComponent()
        ext = comp.getExtents(0)
        cx = int(ext.x + max(1, ext.width // 2))
        cy = int(ext.y + max(1, ext.height // 2))
        _run_xdotool(display_num, ["mousemove", "--sync", str(cx), str(cy), "click", "1"])
        return {"ok": True, "action": "click"}
    if action in ("set_value", "select"):
        edit = node.queryEditableText()
        edit.setTextContents(text or "")
        return {"ok": True, "action": action}
    raise ValueError(f"unsupported AT-SPI action {action!r}")


def handle_request(req: dict[str, Any]) -> dict[str, Any]:
    op = req.get("op")
    display_num = parse_display(req.get("display", ""))
    expected_port = cdp_port_for_display(display_num)
    cdp_port = req.get("cdp_port", expected_port)
    if cdp_port != expected_port:
        raise ValueError(f"cdp_port {cdp_port} does not match display :{display_num}")

    if op == "tree":
        limit = int(req.get("max_nodes") or DEFAULT_MAX_NODES)
        limit = max(1, min(limit, HARD_MAX_NODES))
        cdp_ok, title, cdp_nodes = _collect_cdp_tree(expected_port, limit)
        atspi_ok, atspi_nodes = _collect_atspi_tree(display_num, max(1, limit - len(cdp_nodes)))
        raw = {
            "ok": True,
            "display": f":{display_num}",
            "cdp_port": expected_port,
            "cdp_available": cdp_ok,
            "atspi_available": atspi_ok,
            "title": title or "",
            "nodes": cdp_nodes + atspi_nodes,
        }
        return redact_and_cap_tree(raw, limit)

    if op == "act":
        action = req.get("action")
        if action not in ALLOWED_ACTIONS:
            raise ValueError(f"unsupported action {action!r}")
        node_ref = req.get("node_ref")
        text = req.get("text")
        keys = req.get("keys")
        if text is not None:
            if not isinstance(text, str) or len(text.encode("utf-8")) > MAX_INPUT_TEXT_BYTES or "\x00" in text:
                raise ValueError("invalid text parameter")
        if action == "press_key":
            validated_keys = validate_keys(keys or "")
            if node_ref is not None:
                validate_node_ref(node_ref)
                if node_ref.startswith("cdp:"):
                    _act_cdp(expected_port, "focus", node_ref, None)
                else:
                    _act_atspi(display_num, "focus", node_ref, None)
            _run_xdotool(display_num, ["key", "--clearmodifiers", validated_keys])
            return {"ok": True, "action": "press_key", "display": f":{display_num}"}
        validated_ref = validate_node_ref(node_ref or "")
        if action in ("set_value", "select") and text is None:
            raise ValueError(f"{action} requires text")
        if validated_ref.startswith("cdp:"):
            out = _act_cdp(expected_port, action, validated_ref, text)
        else:
            out = _act_atspi(display_num, action, validated_ref, text)
        out["display"] = f":{display_num}"
        return out

    raise ValueError(f"unknown semantic op {op!r}")


def main() -> int:
    try:
        raw = sys.stdin.read(1024 * 1024)
        req = json.loads(raw)
        if not isinstance(req, dict):
            raise ValueError("request must be a JSON object")
        reply = handle_request(req)
        sys.stdout.write(json.dumps(reply))
        sys.stdout.flush()
        return 0
    except Exception as exc:
        sys.stdout.write(json.dumps({"ok": False, "error": str(exc)}))
        sys.stdout.flush()
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
