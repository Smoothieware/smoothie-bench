#!/usr/bin/env bash
# Usage: check.sh [--only STAGE] [--skip STAGE]   Stages: fmt clippy test types layers provenance lines links ui. Prints one JSON object per stage.
set -uo pipefail
cd "$(dirname "$0")/.."
only=""; skip=""
while [ $# -gt 0 ]; do case "$1" in --only) only="$2"; shift 2;; --skip) skip="$2"; shift 2;; --help|-h) sed -n 2p "$0"; exit 0;; *) echo "unknown flag $1" >&2; exit 2;; esac; done
failed=0
run() { stage="$1"; shift
  [ -n "$only" ] && [ "$only" != "$stage" ] && return; [ "$skip" = "$stage" ] && return
  s=$(date +%s); ok=false
  # Retry only ni-build transport failures (exit 75 or an invalid retrieval receipt), never a real stage failure.
  for attempt in 1 2 3 4; do
    out=$("$@" 2>&1); code=$?
    if [ $code -eq 0 ]; then ok=true; break; fi
    if [ $code -ne 75 ] && ! printf '%s' "$out" | grep -q 'Invalid retrieval metadata'; then break; fi
    sleep 15
  done
  if [ "$ok" != true ]; then
    failed=1
    printf '%s\n' "$out" >&2
  fi
  echo "{\"type\":\"result\",\"stage\":\"$stage\",\"ok\":$ok,\"seconds\":$(( $(date +%s) - s ))}"; }
run fmt cargo fmt --check
run clippy cargo clippy --workspace --all-targets -- -D warnings
run test cargo test --workspace
# Types: the exporter is compiled as usual and then run here; `cargo run` through the build service cannot return its result.
types_job() { target="${CARGO_TARGET_DIR:-/media/arthur/build/smoothie-bench-check/target}"
  CARGO_TARGET_DIR="$target" cargo build -p bench_cli --bin smoothie-bench-cli &&
    "$target/debug/smoothie-bench-cli" export-types --check shared-types/generated; }
run types types_job
run layers scripts/check-layers.sh
run provenance python3 -I scripts/check-provenance.py
run lines python3 -I scripts/check-file-lines.py
run links bun scripts/check-links.ts
# UI: vue-tsc, vitest and vite build in one ni-build whole job (frozen bun.lock); the returned dist is discarded.
ui_job() { python3 -I scripts/check-machine-sizes.py || return 1
  out="/media/arthur/build/smoothie-bench-ui/check-$(date +%Y%m%d-%H%M%S)-$$"
  python3 "$HOME/.local/share/ni-build/bun_smoothie_bench_ui_whole_job.py" --root "$PWD" --project ui \
    --step check --step test --step build --out "$out"; code=$?
  [ -d "$out/dist" ] && rm -rf -- "$out"
  return $code; }
run ui ui_job
echo "{\"type\":\"summary\",\"ok\":$([ $failed = 0 ] && echo true || echo false)}"
exit $failed
