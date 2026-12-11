#!/usr/bin/env bash
# Usage: sync-shared-types.sh --from DIR [--update]   Compares (or copies with --update) returned ts-rs output into shared-types/generated/.
set -euo pipefail
from=""; update=0
while [ $# -gt 0 ]; do case "$1" in --from) from="$2"; shift 2;; --update) update=1; shift;; --help|-h) sed -n 2p "$0"; exit 0;; *) echo "unknown flag $1" >&2; exit 2;; esac; done
[ -d "$from" ] || { echo "--from DIR required" >&2; exit 2; }
dest="$(dirname "$0")/../shared-types/generated"
if [ $update = 1 ]; then cp "$from"/*.ts "$dest"/; else diff -r "$from" "$dest"; fi
