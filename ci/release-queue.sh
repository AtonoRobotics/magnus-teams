#!/bin/sh
# The release queue (decisions/2026-11-28-release-queue.md). The first job of
# every release run. Decides whether this run builds and publishes, and
# writes release=true or release=false to $GITHUB_OUTPUT:
#
#   1. A commit whose fast run did not pass is not released.
#   2. Every other commit is released, in commit order: the run waits until
#      every release run created before it has completed, then builds and
#      publishes. No release run cancels, replaces or skips another, and two
#      never build or publish at once. Fast runs complete in push order
#      (decisions/2026-11-27-fast-runs-fifo.md), and each starts its release
#      run, so the release runs wait, and release, in push order too.
#
# Usage: ci/release-queue.sh REPOSITORY RUN_ID EVENT FAST_RUN_ID FAST_CONCLUSION
# EVENT is workflow_run or workflow_dispatch; for a manual run, FAST_RUN_ID
# and FAST_CONCLUSION are empty. FAST_RUN_ID is kept for the log. Needs GH_TOKEN with actions: read.
set -eu
# The test (ci/release-queue-check.sh) polls faster.
POLL_INTERVAL_SECONDS=${RELEASE_QUEUE_POLL_INTERVAL_SECONDS:-30}
# Under the hosted runner's six-hour job limit (release.yml's queue job).
WAIT_LIMIT_SECONDS=19800
MAX_API_RETRIES=5

repo=${1:?repository} run=${2:?run id} event=${3:?event} fast_conclusion=${5:-}
case $repo in
  *[!A-Za-z0-9._/-]* | /* | */ | *..* | '') echo "::error::invalid repository name" >&2; exit 2 ;;
  */*) ;;
  *) echo "::error::invalid repository name" >&2; exit 2 ;;
esac
case $run in '' | *[!0-9]*) echo "::error::RUN_ID must be digits only" >&2; exit 2 ;; esac
out=${GITHUB_OUTPUT:-/dev/stdout}
summary=${GITHUB_STEP_SUMMARY:-/dev/stderr}
decide() { echo "release=$1" >> "$out"; echo "$2" | tee -a "$summary" >&2; exit 0; }

if [ "$event" != workflow_dispatch ] && [ "$fast_conclusion" != success ]; then
  decide false "Not released: this commit's fast run ended '$fast_conclusion'."
fi

# 2. Wait for every earlier release run. Run ids grow with creation time.
waited=0
failures=0
while :; do
  if raw=$(gh api --paginate "repos/$repo/actions/workflows/release.yml/runs?per_page=100" \
    --jq ".workflow_runs[] | select(.id < $run and .status != \"completed\") | .id"); then
    failures=0
  else
    failures=$((failures + 1))
    if [ "$failures" -ge "$MAX_API_RETRIES" ] || [ "$waited" -ge "$WAIT_LIMIT_SECONDS" ]; then
      echo "::error::gh api failed querying earlier release runs ($failures consecutive failures)" >&2
      exit 1
    fi
    echo "gh api error querying release runs (attempt $failures/$MAX_API_RETRIES); retrying" >&2
    sleep "$POLL_INTERVAL_SECONDS"
    waited=$((waited + POLL_INTERVAL_SECONDS))
    continue
  fi
  if [ -n "$raw" ]; then
    ahead=$(printf '%s\n' "$raw" | sort -n | tr '\n' ' ')
  else
    ahead=
  fi
  [ -n "$ahead" ] || break
  if [ "$waited" -ge "$WAIT_LIMIT_SECONDS" ]; then
    echo "::error::release runs $ahead were still not complete after $WAIT_LIMIT_SECONDS s" >&2
    exit 1
  fi
  echo "waiting for earlier release runs: $ahead" >&2
  sleep "$POLL_INTERVAL_SECONDS"
  waited=$((waited + POLL_INTERVAL_SECONDS))
done

if [ "$event" = workflow_dispatch ]; then
  decide true "Releasing: a manual run, its turn in the queue."
fi
decide true "Releasing: this commit's turn in the queue."
