#!/usr/bin/env bash
# Build the sandbox guest: kernel image and root filesystem, into sandbox/out.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$here/.."
out="$here/out"; cache="$here/cache"
mkdir -p "$out" "$cache"

kernel_url="https://s3.amazonaws.com/spec.ccfc.min/firecracker-ci/v1.15/x86_64/vmlinux-6.1.155"
[ -f "$here/vmlinux.sha256" ] || { echo "missing $here/vmlinux.sha256" >&2; exit 1; }
trap 'rm -f "$out/vmlinux.part"' EXIT HUP INT TERM
if [ ! -f "$out/vmlinux" ]; then
  curl -fsSL --proto '=https' --tlsv1.2 --retry 3 --retry-all-errors --retry-delay 2 \
    --connect-timeout 15 --max-time 300 -o "$out/vmlinux.part" "$kernel_url"
  (cd "$out" && sha256sum -c - <<EOF
$(awk '{ print $1 "  vmlinux.part" }' "$here/vmlinux.sha256")
EOF
  )
  mv "$out/vmlinux.part" "$out/vmlinux"
fi
(cd "$out" && sha256sum -c "$here/vmlinux.sha256")

cargo build --release --locked -p magnus-guest --target x86_64-unknown-linux-musl --manifest-path "$root/Cargo.toml"
# Where cargo put it: a build directory of its own when one is set (as
# ci/on-strix-beta.sh sets one per NAME), as in brokered/build.sh.
cp "${CARGO_TARGET_DIR:-$root/target}/x86_64-unknown-linux-musl/release/magnus-guest" "$cache/magnus-guest"
cp "$here/Dockerfile" "$cache/Dockerfile"
cp "$here/sitecustomize.py" "$cache/sitecustomize.py"
cp "$here/check_tools.py" "$cache/check_tools.py"
rm -rf "$cache/desktop"; cp -r "$here/desktop" "$cache/desktop"
rm -rf "$cache/browser"; mkdir -p "$cache/browser"
cp "$root"/browser/*.js "$cache/browser/"; cp -r "$root/browser/node_modules" "$cache/browser/node_modules"
DOCKER_BUILDKIT=1 docker build --target export --output "type=local,dest=$out" "$cache"
ls -la "$out"
