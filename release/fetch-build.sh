#!/bin/sh
# Fetch the release that the Strix build job left on Strix Beta
# (decisions/2026-11-12-release-builds-on-strix.md). The production server
# builds nothing. It fetches the build, signs it, publishes it and installs it.
#
#   release/fetch-build.sh RUN_ID DEST
#
# Copies the build's programs/, dist/ and brokered/ into DEST. Copies its
# sandbox image (and the computer's, computer.ext4) into the local image store (~/magnus-ci/sandbox/<hash>, or
# MAGNUS_SANDBOX_STORE) only when the store does not already hold it, since
# an image is a few gigabytes and changes only with the sandbox's sources.
# Prints the image's directory.
#
# Strix Beta is reached over the wired link when it answers, the Wi-Fi LAN
# address otherwise (ci/strix-beta-host.sh); STRIX_BETA overrides it.
set -eu
[ $# = 2 ] || { echo "usage: release/fetch-build.sh RUN_ID DEST" >&2; exit 2; }
run=$1 dest=$2
case $run in '' | *[!0-9]*) echo "RUN_ID: digits only" >&2; exit 2 ;; esac
STRIX_BETA_LAN_HOST_KEY_ALIAS=strix-beta
export STRIX_BETA_LAN_HOST_KEY_ALIAS
read -r host host_key_alias <<EOF
$(sh "$(dirname "$0")/../ci/strix-beta-host.sh")
EOF
echo "fetching from $host" >&2
ssh_="ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=15 -o HostKeyAlias=$host_key_alias"
src=magnus-teams-release/$run
rm -rf "$dest" && mkdir -p "$dest"
rsync -a -e "$ssh_" "$host:$src/programs" "$host:$src/dist" "$host:$src/brokered" "$host:$src/commit" "$host:$src/SHA256SUMS" "$dest/" >&2
if $ssh_ -- "$host" "[ -d $src/browser_node_modules ]" </dev/null 2>/dev/null; then
  rsync -a -e "$ssh_" "$host:$src/browser_node_modules" "$dest/" >&2
fi
h=$($ssh_ -- "$host" "cat $src/image-hash")
case $h in '' | *[!0-9a-f]*) echo "bad image hash from the build: $h" >&2; exit 3 ;; esac
[ "${#h}" -eq 16 ] || { echo "bad image hash from the build: $h" >&2; exit 3; }
if head_sha=$(git rev-parse HEAD 2>/dev/null); then
  got_commit=$(tr -d ' \n' < "$dest/commit")
  [ "$got_commit" = "$head_sha" ] || { echo "build commit mismatch: got $got_commit, expected $head_sha" >&2; exit 3; }
fi
store=${MAGNUS_SANDBOX_STORE:-$HOME/magnus-ci/sandbox}
mkdir -p "$store"
exec 9> "$store/.lock"
flock 9
part=
trap 'rm -rf "${part:-}"' EXIT HUP INT TERM
if [ ! -f "$store/$h/vmlinux" ] || [ ! -f "$store/$h/rootfs.ext4" ] || [ ! -f "$store/$h/computer.ext4" ]; then
  part=$(mktemp -d "$store/.$h.XXXXXX")
  rsync -a --sparse -e "$ssh_" "$host:$src/image/vmlinux" "$host:$src/image/rootfs.ext4" "$host:$src/image/computer.ext4" "$part/" >&2
  rm -rf "$store/$h"
  mv -T "$part" "$store/$h"
  part=
fi
touch "$store/$h"
ln -s "$store/$h" "$dest/image"
(cd "$dest" && sha256sum -c SHA256SUMS >/dev/null)
rm -f "$dest/image"
# The store keeps this image and the one before it, as sandbox/image.sh does.
{ ls -dt "$store"/????????????????/ 2>/dev/null || true; } | tail -n +3 | while IFS= read -r old; do
  [ -n "$old" ] && rm -rf -- "$old"
done
echo "$store/$h"
