#!/usr/bin/env bash
# Install Magnus's voice service on a machine with a GPU, as its user:
#
#     bash voice/install.sh --host 10.0.1.11 --allow 10.0.1.2
#
# --host       the address it answers on (the one the Magnus server reaches)
# --allow      the Magnus server's address (comma-separated; this machine's
#              own --host and 127.0.0.1 are added)
# --port       8790 by default
# --voice      US_Emma by default; UK_Charlotte and UK_George are the others
# --torch-index  the PyTorch wheels for this GPU; AMD's gfx1151 (Radeon 8060S,
#              Strix Halo) by default. An NVIDIA machine passes
#              https://download.pytorch.org/whl/cu128 or the like.
#
# It installs the voice, Ming-3.0-tts-0.5B (MIT), and speech to text,
# Whisper large-v3-turbo (MIT), at pinned versions, into ~/.magnus-voice
# (MAGNUS_VOICE_HOME), runs them as the user service magnus-voice, waits
# until it answers, and prints the line for magnus.toml.
set -euo pipefail

host="" allow="" port=8790 voice="US_Emma"
torch_index="https://repo.amd.com/rocm/whl/gfx1151/"
while [ $# -gt 0 ]; do
  case $1 in
    --host) host=$2; shift 2 ;;
    --allow) allow=$2; shift 2 ;;
    --port) port=$2; shift 2 ;;
    --voice) voice=$2; shift 2 ;;
    --torch-index) torch_index=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
[ -n "$host" ] && [ -n "$allow" ] || { sed -n '2,13p' "$0"; exit 2; }

# Pinned: the voice's code and weights, and the listener's weights.
ming_repo=https://github.com/inclusionAI/Ming-3.0-tts
ming_commit=c88c023ea6ccc08fd1e7a1d289cb6246c21deff1
ming_weights=inclusionAI/Ming-3.0-tts-0.5B
ming_revision=ffd36ab5764c39c7e5565dfed66a3aeeced58ab9
whisper=openai/whisper-large-v3-turbo
whisper_revision=41f01f3fe87f28c78e2fbf8b568835947dd65ed9

here="$(cd "$(dirname "$0")" && pwd)"
dest="${MAGNUS_VOICE_HOME:-$HOME/.magnus-voice}"
mkdir -p "$dest/service"
command -v ffmpeg >/dev/null || { echo "ffmpeg is needed: sudo apt install ffmpeg" >&2; exit 1; }
export PATH="$HOME/.local/bin:$PATH"
command -v uv >/dev/null || curl -LsSf https://astral.sh/uv/install.sh | sh

echo "The model's code, at $ming_commit"
[ -d "$dest/Ming-3.0-tts/.git" ] || git clone -q "$ming_repo" "$dest/Ming-3.0-tts"
git -C "$dest/Ming-3.0-tts" fetch -q origin "$ming_commit"
git -C "$dest/Ming-3.0-tts" checkout -q "$ming_commit"

echo "Python, PyTorch for this GPU, and the model's own packages"
[ -x "$dest/venv/bin/python" ] || uv venv -q --python 3.12 "$dest/venv"
export VIRTUAL_ENV="$dest/venv"
uv pip install -q --index-url "$torch_index" torch torchaudio
grep -viE '^\s*(torch|torchaudio|flash)' "$dest/Ming-3.0-tts/requirements.txt" > "$dest/requirements.txt"
uv pip install -q -r "$dest/requirements.txt" pynini==2.1.6

echo "The weights: $ming_weights@$ming_revision, $whisper@$whisper_revision"
"$dest/venv/bin/python" - "$dest" "$ming_weights" "$ming_revision" "$whisper" "$whisper_revision" <<'PY'
import sys
from huggingface_hub import snapshot_download
dest, ming, ming_rev, whisper, whisper_rev = sys.argv[1:]
snapshot_download(ming, revision=ming_rev, local_dir=f"{dest}/Ming-3.0-tts-0.5B")
snapshot_download(whisper, revision=whisper_rev, local_dir=f"{dest}/whisper-large-v3-turbo")
PY

cp "$here/server.py" "$here/speak.py" "$here/listen.py" "$dest/service/"
echo "$ming_commit $ming_revision $whisper_revision" > "$dest/VERSION"

unit="$HOME/.config/systemd/user/magnus-voice.service"
mkdir -p "$(dirname "$unit")"
cat > "$unit" <<EOF
[Unit]
Description=Magnus voice service (speech to text and Magnus's voice)
After=network-online.target

[Service]
Environment=MAGNUS_VOICE_HOME=$dest
Environment=HF_HUB_OFFLINE=1
# The model logs each text it speaks, and draws progress bars; neither
# belongs in the journal (what people hear is theirs).
Environment=LOGURU_LEVEL=WARNING
Environment=TQDM_DISABLE=1
ExecStart=$dest/venv/bin/python $dest/service/server.py --host $host --port $port --allow $allow,$host,127.0.0.1 --voice $voice --listen-model $dest/whisper-large-v3-turbo
Restart=always
RestartSec=5

[Install]
WantedBy=default.target
EOF
systemctl --user daemon-reload
systemctl --user enable -q magnus-voice
systemctl --user restart magnus-voice
loginctl show-user "$USER" -p Linger | grep -q yes || echo "Note: without lingering (sudo loginctl enable-linger $USER) the service stops when $USER logs out."

echo "Waiting for the voice to load..."
for _ in $(seq 1 120); do
  if curl -fsS "http://$host:$port/health" 2>/dev/null; then
    echo
    if command -v ufw >/dev/null && sudo -n ufw status 2>/dev/null | grep -q "Status: active"; then
      echo
      echo "This machine's firewall is on; let the Magnus server in, once:"
      for a in ${allow//,/ }; do echo "  sudo ufw allow proto tcp from $a to $host port $port comment 'magnus-voice'"; done
    fi
    cat <<EOF

Installed. Add to the Magnus server's magnus.toml, then restart it:

[voice]
url = "http://$host:$port"
EOF
    exit 0
  fi
  sleep 2
done
echo "It did not answer; see: journalctl --user -u magnus-voice" >&2
exit 1
