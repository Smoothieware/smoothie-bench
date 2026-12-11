#!/usr/bin/env bash
# Usage: scratch-init.sh --task NAME   Verifies scratch disks are mounted and creates marked folders.
set -euo pipefail
task=""
while [ $# -gt 0 ]; do case "$1" in --task) task="$2"; shift 2;; --help|-h) sed -n 2p "$0"; exit 0;; *) echo "unknown flag $1" >&2; exit 2;; esac; done
[ -n "$task" ] || { echo "--task required" >&2; exit 2; }
for root in /media/arthur/tmp /media/arthur/build; do
  findmnt "$root" >/dev/null || { echo "{\"type\":\"error\",\"message\":\"$root not mounted\"}"; exit 1; }
  d="$root/$task"; mkdir -p "$d"; touch "$d/.scratch-reaper"; echo "$task $(date '+%Y-%m-%d %H:%M:%S')" > "$d/.owner"
  echo "{\"type\":\"result\",\"path\":\"$d\"}"
done
