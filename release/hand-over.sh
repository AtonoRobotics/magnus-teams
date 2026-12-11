#!/bin/sh
# Leave this run's build where the production server fetches it
# (release/fetch-build.sh, decisions/2026-11-12-release-builds-on-strix.md).
# Run on Strix Beta by the release job's build, from the checkout's root.
#
#   release/hand-over.sh RUN_ID IMAGE_DIR BROKERED_DIR
#
# Writes ~/magnus-teams-release/RUN_ID/ with programs/ (those named in
# release/server-programs, from target/release), dist/ (the desktop
# packages), brokered/ (the connectors' server images), image (a link to
# the directory of the sandbox image and the computer's, computer.ext4) and image-hash. Keeps the last three runs.
set -eu
run=${1:?usage: release/hand-over.sh RUN_ID IMAGE_DIR BROKERED_DIR} image=${2:?} brokered=${3:?}
case $run in '' | *[!0-9]*) echo "RUN_ID: digits only" >&2; exit 2 ;; esac
image_abs=$(readlink -f "$image")
[ -d "$image_abs" ] || { echo "IMAGE_DIR does not exist: $image" >&2; exit 2; }
root=$HOME/magnus-teams-release
out=$root/$run
mkdir -p "$root"
tmp=$(mktemp -d "$root/.tmp-$run.XXXXXX")
trap 'rm -rf "$tmp"' EXIT HUP INT TERM
mkdir -p "$tmp/programs" "$tmp/brokered"
while IFS= read -r p || [ -n "$p" ]; do
  [ -n "$p" ] || continue
  cp "target/release/$p" "$tmp/programs/"
done < release/server-programs
cp -r dist "$tmp/dist"
cp "$brokered"/*.cpio "$tmp/brokered/"
if [ -d browser/node_modules ]; then
  cp -a browser/node_modules "$tmp/browser_node_modules"
fi
ln -s "$image_abs" "$tmp/image"
basename "$image_abs" > "$tmp/image-hash"
git rev-parse HEAD > "$tmp/commit"
(cd "$tmp" && sha256sum programs/* dist/* brokered/*.cpio image/vmlinux image/rootfs.ext4 image/computer.ext4 > SHA256SUMS)
rm -rf "$out" && mv -T "$tmp" "$out"
trap - EXIT HUP INT TERM
{ ls -dt "$root"/*/ 2>/dev/null || true; } | tail -n +4 | while IFS= read -r old; do
  [ -n "$old" ] && rm -rf -- "$old"
done
