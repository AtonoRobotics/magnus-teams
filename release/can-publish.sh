#!/bin/sh
# Whether this run publishes.
#
#   release/can-publish.sh CONFIG MUST
#
# Prints 1 when this runner has the release key (~/.magnus-teams-release/update.key,
# or MAGNUS_RELEASE_KEY) and the server at CONFIG, whose updates directory
# the owner's app reads; else 0. With MUST=1 (master, a tag), a runner that
# lacks either fails here, before anything is built. The key alone used to
# decide: strix-beta got the key and has no server, so master run
# 42097633195 published the test build into a directory no app reads and
# then failed installing on a server that is not there (#204).
set -eu
config=$1
must=$2
key=${MAGNUS_RELEASE_KEY:-$HOME/.magnus-teams-release/update.key}
if [ -r "$key" ] && [ -f "$config" ]; then
  if [ "$must" = 1 ]; then
    mode=$(stat -c '%a' "$key" 2>/dev/null || echo "")
    case $mode in
      *00) ;;
      *) echo "release key permissions are too open ($mode): run chmod 0600 $key" >&2; exit 1 ;;
    esac
  fi
  echo 1
  exit 0
fi
if [ "$must" = 1 ]; then
  [ -r "$key" ] || echo "this run publishes, and this runner has no readable release key ($key)" >&2
  [ -f "$config" ] || echo "this run publishes, and this runner has no server ($config)" >&2
  exit 1
fi
echo 0
