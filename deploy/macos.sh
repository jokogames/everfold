#!/usr/bin/env bash
# Builds the macOS files on a GitHub machine, unless none is free: then gives up at once.
#
#   deploy/macos.sh <branch or tag> <label> <folder for the files>
#
# Starts build-macos.yml on that ref and waits for a machine to take it, MACOS_WAIT seconds at most
# (120 by default). No machine: the run is cancelled, a warning is written and the script succeeds
# with no file. A build that fails makes the script fail. Needs gh, signed in, with GH_REPO set.
set -euo pipefail

ref=$1 label=$2 out=$3
wait=${MACOS_WAIT:-120}
workflow=build-macos.yml
run=""

result() { [ -z "${GITHUB_OUTPUT:-}" ] || echo "built=$1" >> "$GITHUB_OUTPUT"; }
# One field of the run; empty when GitHub does not answer, to ask again.
run_field() { gh run view "$run" --json "$1" -q "$2" 2>/dev/null || true; }
# Nothing is left running when CI itself is cancelled.
trap '[ -z "$run" ] || gh run cancel "$run" >/dev/null 2>&1 || true; exit 130' INT TERM

gh workflow run "$workflow" --ref "$ref" -f ci="$label"

for _ in $(seq 20); do
  sleep 3
  run=$(gh run list --workflow "$workflow" --limit 20 --json databaseId,displayTitle \
    -q "[.[] | select(.displayTitle == \"Build macOS ($label)\")][0].databaseId // empty" || true)
  [ -z "$run" ] || break
done
[ -n "$run" ] || { echo "::error::the macOS build was asked for but its run cannot be found"; exit 1; }
echo "macOS build: $(run_field url .url)"

start=$SECONDS
while :; do
  # A job no machine has taken has no runner name, whatever GitHub calls its status.
  [ -z "$(gh api "repos/$GH_REPO/actions/runs/$run/jobs" -q ".jobs[0].runner_name // empty" 2>/dev/null || true)" ] || break
  if [ $((SECONDS - start)) -ge "$wait" ]; then
    gh run cancel "$run" || true
    echo "::warning::no macOS machine within $wait s: this version goes out without macOS"
    result false
    exit 0
  fi
  sleep 10
done

echo "A machine took it after $((SECONDS - start)) s; building."
until [ "$(run_field status .status)" = completed ]; do sleep 20; done
conclusion=$(run_field conclusion .conclusion)
if [ "$conclusion" != success ]; then
  gh run view "$run" --log-failed | tail -n 60 || true
  echo "::error::the macOS build ended with: ${conclusion:-no answer}"
  exit 1
fi
gh run download "$run" --name macos --dir "$out"
ls -l "$out"
result true
