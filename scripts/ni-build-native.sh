#!/usr/bin/env bash
# Usage: ni-build-native.sh --root ABS [--include REL]... [--cwd REL] --out DIR -- COMMAND ARGS
# Wrapper for the ni-build native C++ route (`ni-build arm`). Refuses --out outside the scratch roots.
set -euo pipefail
out=""; args=()
while [ $# -gt 0 ]; do case "$1" in
  --out) out="$2"; args+=("$1" "$2"); shift 2;;
  --help|-h) sed -n 2,3p "$0"; exit 0;;
  *) args+=("$1"); shift;; esac; done
case "$out" in /media/arthur/build/*|/media/arthur/tmp/*) ;; *) echo '{"type":"error","message":"--out must be under /media/arthur/build or /media/arthur/tmp"}'; exit 2;; esac
mkdir -p "$out"
ni-build arm "${args[@]}"
