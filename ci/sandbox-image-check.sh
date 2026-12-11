#!/bin/sh
# The sandbox image is kept by a hash of its sources (sandbox/image.sh), so
# every folder sandbox/build.sh copies into it must be in that hash. One
# that is not changes the code without changing the image: the browser's
# sidecar did, and VMs ran the old one (decisions/2026-12-05-artifacts.md).
set -eu
cd "$(dirname "$0")/.."
fail=0
for d in $(grep -o '"\{0,1\}\$root"\{0,1\}/[a-z_-]*/' sandbox/build.sh | sed 's|.*/\([a-z_-]*\)/$|\1|' | sort -u); do
  grep -q "HEAD:$d[;) ]" sandbox/image.sh || { echo "FAIL: sandbox/build.sh copies $d/ into the image, but sandbox/image.sh does not hash it"; fail=1; }
done
exit $fail
