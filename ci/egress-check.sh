#!/bin/sh
# Checks that an HTTP client is built only where the allowlist below says
# (decisions/2026-11-23-one-egress-client.md). An address someone else chose
# (an added app's, every address its sign-in names, a generated connector's,
# a page the agent fetches) is reached only through
# crates/magnus/src/egress_client.rs, which checks and pins every address and
# every redirect. Every other file here reaches a fixed address the operator
# configured, or is not the server, and says which.
#
# Test code is not checked: files named *_tests.rs, tests.rs or testing.rs,
# and a file's `#[cfg(test)] mod ... {` to its end.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

# path: why it may build a client.
allowed='
crates/magnus/src/egress_client.rs: the one client for addresses someone else chose, and configured clients for fixed config addresses
crates/adapter-anthropic/src/lib.rs: a model adapter, reaching the model provider the operator configured
crates/adapter-gemini/src/lib.rs: a model adapter, reaching the model provider the operator configured
crates/adapter-openai/src/lib.rs: a model adapter, reaching the model provider the operator configured
crates/local/src/lib.rs: the local program on a computer, reaching its own server
desktop/src-tauri/src/bridge.rs: the desktop app, reaching its own server
desktop/src-tauri/src/pin.rs: the desktop app, reaching its own server
'

export EGRESS_ALLOWED="$allowed"
python3 -I - <<'PY'
import os
import pathlib
import re
import sys

CLIENT_RE = re.compile(
    r"(?:Client::builder|Client::new|ClientBuilder::new|Client::default|reqwest::get|reqwest::blocking)(?:[^A-Za-z0-9_]|$)"
)
CFG_TEST_RE = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")
MOD_START_RE = re.compile(r"(?:pub(?:\([^)]+\))?\s+)?mod\s+[A-Za-z0-9_]+\s*\{")
RAW_RE = re.compile(r'b?r(#*)"')
CHAR_RE = re.compile(r"b?'(?:\\(?:x[0-9A-Fa-f]{2}|u\{[0-9A-Fa-f_]+\}|.)|[^'\\\n])'")

allowed_paths = set()
for entry in os.environ["EGRESS_ALLOWED"].splitlines():
    entry = entry.strip()
    if entry:
        allowed_paths.add(entry.split(": ", 1)[0])

def iter_sources():
    roots = ["crates", "desktop/src-tauri/src", "brokered", "sandbox"]
    paths = []
    for base in roots:
        bp = pathlib.Path(base)
        if not bp.exists():
            continue
        for p in bp.rglob("*.rs"):
            posix = p.as_posix()
            parts = p.parts
            if "target" in parts or "tests" in parts:
                continue
            if p.name.endswith("_tests.rs") or p.name in ("tests.rs", "testing.rs"):
                continue
            paths.append(posix)
    return sorted(set(paths))

def non_test_code_with_lines(text: str):
    """Strip Rust comments and #[cfg(test)] mod { ... } blocks while preserving line numbers."""
    n = len(text)
    i = 0
    line = 1
    out = []
    pending_cfg_test = False
    test_depth = 0

    def emit(ch: str):
        if test_depth == 0:
            out.append(ch)
        elif ch == "\n":
            out.append("\n")
        else:
            out.append(" ")

    while i < n:
        ch = text[i]
        # Line comment
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                emit(" ")
                i += 1
            continue
        # Block comment (nestable in Rust)
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            depth = 1
            emit(" ")
            emit(" ")
            i += 2
            while i < n and depth > 0:
                if text[i] == "/" and i + 1 < n and text[i + 1] == "*":
                    depth += 1
                    emit(" ")
                    emit(" ")
                    i += 2
                elif text[i] == "*" and i + 1 < n and text[i + 1] == "/":
                    depth -= 1
                    emit(" ")
                    emit(" ")
                    i += 2
                else:
                    if text[i] == "\n":
                        line += 1
                        out.append("\n")
                    else:
                        out.append(" ")
                    i += 1
            continue
        # Raw strings r#"..."# / br#"..."#
        if ch in ("r", "b"):
            raw_m = RAW_RE.match(text, i)
            if raw_m:
                hashes = raw_m.group(1)
                tok = raw_m.group(0)
                for c in tok:
                    emit(c)
                i += len(tok)
                end_pat = '"' + hashes
                while i < n:
                    if text.startswith(end_pat, i):
                        for c in end_pat:
                            emit(c)
                        i += len(end_pat)
                        break
                    c = text[i]
                    if c == "\n":
                        line += 1
                        out.append("\n")
                    else:
                        emit(c)
                    i += 1
                continue
        # Normal / byte strings "..." / b"..."
        if ch == '"' or (ch == "b" and i + 1 < n and text[i + 1] == '"'):
            if ch == "b":
                emit("b")
                i += 1
            emit('"')
            i += 1
            while i < n:
                c = text[i]
                if c == "\\" and i + 1 < n:
                    emit(c)
                    i += 1
                    nc = text[i]
                    if nc == "\n":
                        line += 1
                        out.append("\n")
                    else:
                        emit(nc)
                    i += 1
                    continue
                if c == "\n":
                    line += 1
                    out.append("\n")
                else:
                    emit(c)
                i += 1
                if c == '"':
                    break
            continue
        # Char / byte literals ('a', '\n', '\'' ) without mistaking lifetimes ('a)
        if ch == "'" or (ch == "b" and i + 1 < n and text[i + 1] == "'"):
            m_char = CHAR_RE.match(text, i)
            if m_char:
                lit = m_char.group(0)
                for c in lit:
                    emit(c)
                i += len(lit)
                continue
        if test_depth == 0:
            if ch == "#":
                m_cfg = CFG_TEST_RE.match(text, i)
                if m_cfg:
                    pending_cfg_test = True
                    for c in m_cfg.group(0):
                        emit(c)
                    i = m_cfg.end()
                    continue
            if pending_cfg_test:
                if ch in " \t\r\n":
                    pass
                elif text.startswith("#[", i):
                    pass
                else:
                    m_mod = MOD_START_RE.match(text, i)
                    if m_mod:
                        test_depth = 1
                        for c in m_mod.group(0):
                            out.append("\n" if c == "\n" else " ")
                        i = m_mod.end()
                        pending_cfg_test = False
                        continue
                    elif ch == ";":
                        pending_cfg_test = False
                    elif not text[i].isalnum():
                        pending_cfg_test = False
            if ch == ";":
                pending_cfg_test = False
        else:
            if ch == "{":
                test_depth += 1
                emit(" ")
                i += 1
                continue
            if ch == "}":
                test_depth -= 1
                emit(" ")
                i += 1
                continue

        if ch == "\n":
            line += 1
            out.append("\n")
        else:
            emit(ch)
        i += 1

    return "".join(out)

found_by_path = {}
for path in iter_sources():
    src = pathlib.Path(path).read_text(encoding="utf-8", errors="replace")
    stripped = non_test_code_with_lines(src)
    orig_lines = src.splitlines()
    for lineno, (sline, oline) in enumerate(zip(stripped.splitlines(), orig_lines), 1):
        if CLIENT_RE.search(sline):
            found_by_path.setdefault(path, []).append((lineno, oline))

fail = 0
for path, hits in sorted(found_by_path.items()):
    if path not in allowed_paths:
        for lineno, oline in hits:
            print(f"FAIL: {path}:{lineno}: {oline}", file=sys.stderr)
            print(
                "  an HTTP client is built outside the allowlist in ci/egress-check.sh: reach an address someone else chose through crate::egress_client, or add this file to the allowlist with the fixed address it reaches",
                file=sys.stderr,
            )
            fail = 1

for path in sorted(allowed_paths):
    if path not in found_by_path:
        print(f"FAIL: {path} is allowlisted in ci/egress-check.sh but builds no client; remove it", file=sys.stderr)
        fail = 1

if fail == 0:
    print("egress check passed")
sys.exit(fail)
PY
