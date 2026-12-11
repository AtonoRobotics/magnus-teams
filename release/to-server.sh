#!/usr/bin/env bash
# Put this checkout on the build box's own server (DECISIONS.md, "Master
# runs on the build box's server"): run by CI for every master build.
#
#   release/to-server.sh CONFIG VERSION NOTES_FILE [PROGRAMS_DIR]
#
# CONFIG is that server's magnus.toml. Its programs (those named in
# release/server-programs, release builds, from PROGRAMS_DIR: by default
# target/release, or in CI the build its pull request's run kept), the
# browser sidecar (`browser/`, which the config's `[browser] command` runs
# from the install directory) and the sandbox image those
# programs were tested with (sandbox/image.sh) go in as a signed server
# release, which the server installs by itself, with rollback
# (crates/magnus/src/update.rs); this waits until it runs VERSION.
#
# The image goes in as two links, named as the config's `[sandbox]
# kernel_image` and `rootfs`, which name files in the install directory: the
# links point at the server's own copy of the image, in `sandbox/` beside
# that directory (never into CI's store, which is pruned). So a release and
# its image are switched, and rolled back, together; the server keeps the
# images of its running release and of the one kept for rollback.
#
# The log's tables are brought up to date first when an `admin-url` file (the
# Postgres admin address, readable by its owner only) is beside the config.
set -euo pipefail
config=$1 version=$2 notes=$3 programs=${4:-target/release}
cd "$(dirname "$0")/.."
bins=()
while IFS= read -r p || [ -n "$p" ]; do
  [ -n "$p" ] || continue
  bins+=("$programs/$p")
done < release/server-programs

# The settings this needs, with the server's own defaults.
mapfile -d '' -t cfg_vals < <(python3 -I - "$config" <<'EOF'
import sys, tomllib, os
c = tomllib.load(open(sys.argv[1], "rb"))
a, u, s = c["server"], c.get("updates", {}), c["sandbox"]
for v in (
    a["listen"],
    u.get("dir") or os.path.join(a["state_dir"], "updates"),
    str(u.get("check_minutes", 60)),
    str(u.get("automatic", True)).lower(),
    s["kernel_image"],
    s["rootfs"],
):
    sys.stdout.buffer.write(str(v).encode("utf-8") + b"\0")
EOF
)
listen=${cfg_vals[0]}
updates=${cfg_vals[1]}
minutes=${cfg_vals[2]}
automatic=${cfg_vals[3]}
kernel=${cfg_vals[4]}
rootfs=${cfg_vals[5]}
install=$(dirname "$kernel")
[ "$(dirname "$rootfs")" = "$install" ] && [ -f "$install/VERSION" ] ||
  { echo "the config's [sandbox] kernel_image and rootfs must name files in the install directory (with its VERSION): $kernel, $rootfs" >&2; exit 2; }
own="$(dirname "$install")/sandbox"

admin="$(dirname "$config")/admin-url"
if [ -r "$admin" ]; then
  "$programs/magnus" migrate --config "$config" --admin-url-file "$admin"
else
  echo "::warning::no $admin: the log's tables were not migrated"
fi

# The server's own copy of the image, and the release's links to it. The
# image holds the browser with its packages, which a fresh checkout does not
# have (the magnus-teams release's first runs, 2026-11-09: "cannot stat
# browser/node_modules").
# The release job builds on Strix and hands over the image it built, as
# MAGNUS_IMAGE (decisions/2026-11-12-release-builds-on-strix.md); without
# one it is built here.
if [ -n "${MAGNUS_IMAGE:-}" ]; then
  image=$MAGNUS_IMAGE
else
  browser_lock=$(sha256sum browser/package-lock.json | cut -d' ' -f1)
  if [ ! -d browser/node_modules ] || [ "$(cat browser/node_modules/.lock-sha 2>/dev/null || true)" != "$browser_lock" ]; then
    npm ci --prefix browser --ignore-scripts --no-audit --no-fund
    printf '%s\n' "$browser_lock" > browser/node_modules/.lock-sha
  fi
  image=$(sandbox/image.sh)
fi
h=$(basename "$image")
mkdir -p "$own"
img_part=
links=
cleanup() { rm -rf "${img_part:-}" "${links:-}"; }
trap cleanup EXIT HUP INT TERM
if [ ! -f "$own/$h/vmlinux" ] || [ ! -f "$own/$h/rootfs.ext4" ] || [ ! -f "$own/$h/computer.ext4" ]; then
  img_part=$(mktemp -d "$own/.$h.XXXXXX")
  cp --sparse=always "$image/vmlinux" "$image/rootfs.ext4" "$image/computer.ext4" "$img_part/"
  rm -rf "$own/$h"
  mv -T "$img_part" "$own/$h"
  img_part=
fi
links=$(mktemp -d)
ln -s "../sandbox/$h/vmlinux" "$links/$(basename "$kernel")"
ln -s "../sandbox/$h/rootfs.ext4" "$links/$(basename "$rootfs")"
# The computer's base image (decisions/2026-11-13-minimal-computer-image.md),
# under its own name: computerd installs this one, never the sandbox's.
ln -s "../sandbox/$h/computer.ext4" "$links/computer.ext4"
# The images' sha256, signed with the release: computerd's own update
# (`magnus-computerd self-update`, as root) copies the images out of the
# server's directory and installs them only when they match. The base
# image's (computer.ext4) is also the id computerd gives it, which Magnus
# compares.
if ! grep -q ' computer.ext4$' "$own/$h/images.sha256" 2>/dev/null; then
  (cd "$own/$h" && sha256sum vmlinux rootfs.ext4 computer.ext4 > images.sha256.part && mv images.sha256.part images.sha256)
fi
cp "$own/$h/images.sha256" "$links/images.sha256"

# The catalog's brokered connectors' server images (release/brokered-images,
# built from this checkout by brokered/build.sh), beside the programs in
# `brokered-images`, where the server looks for them; every image a
# catalog manifest names is among them.
images="$links/brokered-images"
mkdir -p "$images"
# Handed over built, as MAGNUS_BROKERED_IMAGES, like the sandbox image.
if [ -n "${MAGNUS_BROKERED_IMAGES:-}" ]; then
  cp "$MAGNUS_BROKERED_IMAGES"/*.cpio "$images/"
else
  while IFS= read -r p || [ -n "$p" ]; do
    [ -n "$p" ] || continue
    brokered/build.sh "$p" "$images" > /dev/null
  done < release/brokered-images
fi
python3 -I - "$images" catalog/*.toml <<'EOF'
import sys, tomllib, os
for f in sys.argv[2:]:
    m = tomllib.load(open(f, "rb"))
    if m.get("kind") == "brokered" and not os.path.exists(os.path.join(sys.argv[1], m["endpoint"].removeprefix("sha256:") + ".cpio")):
        sys.exit(f"{f} names the server image {m['endpoint']}, which this checkout does not build (release/brokered-images)")
EOF

browser_lock=$(sha256sum browser/package-lock.json | cut -d' ' -f1)
if [ -n "${MAGNUS_BROWSER_MODULES:-}" ] && [ -d "$MAGNUS_BROWSER_MODULES" ] && [ "$(cat "$MAGNUS_BROWSER_MODULES/.lock-sha" 2>/dev/null || true)" = "$browser_lock" ]; then
  rm -rf browser/node_modules
  cp -a "$MAGNUS_BROWSER_MODULES" browser/node_modules
else
  npm ci --prefix browser --omit=dev --ignore-scripts --no-audit --no-fund
  printf '%s\n' "$browser_lock" > browser/node_modules/.lock-sha
fi
# The browser's jail needs root, which the server's own update does not
# have: `magnus check` refuses a release on a machine without it.
if ! /usr/local/lib/magnus/bwrap --version > /dev/null 2>&1; then
  sudo -n sh config/install-browser-jail.sh "$(id -un)" ||
    { echo "this machine has no browser jail: run config/install-browser-jail.sh with sudo" >&2; exit 1; }
fi
release/publish.sh server "$version" "$updates" "$notes" \
  "${bins[@]}" browser config/install-browser-jail.sh config/install-computerd.sh config/magnus-computerd.service "$images" \
  "$links/$(basename "$kernel")" "$links/$(basename "$rootfs")" "$links/computer.ext4" "$links/images.sha256"
channel=${MAGNUS_CHANNEL:-production}
case $channel in
  production) latest_manifest="$updates/server/latest.json" ;;
  test | development) latest_manifest="$updates/server/$channel/latest.json" ;;
  *) echo "no channel $channel: production, test or development" >&2; exit 2 ;;
esac
published=$(python3 -I -c 'import json, sys; print(json.load(open(sys.argv[1]))["version"])' "$latest_manifest")
[ "$published" = "$version" ] || exit 0
if [ "$automatic" != true ] || [ "$minutes" = 0 ]; then
  echo "::warning::the server does not look for releases by itself: install $version from the app"
  exit 0
fi

# A look every `check_minutes`, a minute for running tasks' current step,
# and the start.
deadline=$(( $(date +%s) + (minutes + 3) * 60 ))
until [ "$(curl -fsS --connect-timeout 5 --max-time 15 "http://$listen/v1/version" 2>/dev/null | python3 -I -c 'import json, sys; print(json.load(sys.stdin)["version"])' 2>/dev/null)" = "$version" ]; do
  [ "$(date +%s)" -lt "$deadline" ] || { echo "the server did not start $version within $((minutes + 3)) minutes" >&2; exit 1; }
  sleep 10
done
echo "the server runs $version, with the sandbox image $h"

# Images neither the running release nor the one kept for rollback uses.
keep_cur=$(dirname "$(readlink -f "$kernel")")
keep_prev=
if [ -e "$install.prev/$(basename "$kernel")" ]; then
  keep_prev=$(dirname "$(readlink -f "$install.prev/$(basename "$kernel")")")
fi
if [ -n "$keep_cur" ]; then
  for d in "$own"/*; do
    [ -d "$d" ] || continue
    [ "$d" = "$keep_cur" ] || [ "$d" = "$keep_prev" ] || rm -rf -- "$d"
  done
fi
