#!/usr/bin/env bash
# Builds the smoothie-control web app (with its embed mode) through ni-build and stages it in
# third_party/smoothie-control-dist/, which the bench serves under /control/ (BENCH_CONTROL_DIR overrides the folder).
# Usage: tools/stage_control.sh [SMOOTHIE_CONTROL_CHECKOUT]   (default ../smoothie-control)
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
src="$(cd "${1:-$here/../smoothie-control}" && pwd)"
scratch="/media/arthur/build/smoothie-bench-control"
mkdir -p "$scratch/out" && touch "$scratch/.scratch-reaper"
rm -rf "$scratch/out"/* "$src/build-output" 2>/dev/null || true
(cd "$src" && NI_BUILD_HOST="${NI_BUILD_HOST:-auto}" ni-build arm --root "$src" \
  --include package.json --include bun.lock --include bunfig.toml --include tsconfig.json \
  --include packages --include web/package.json --include web/index.html --include web/vite.config.ts --include web/tsconfig.json --include web/tsconfig.tools.json --include web/src --include web/scripts --include demos --include desktop/src --include examples --include themes --include contracts \
  --include assets --include native \
  --out "$scratch/out" -- bash web/scripts/build-remote.sh)
tgz="$(find "$scratch/out" -name dist.tgz | head -1)"
[ -n "$tgz" ] || { echo "stage_control: no dist.tgz returned" >&2; exit 1; }
dest="$here/third_party/smoothie-control-dist"
rm -rf "$dest" && mkdir -p "$dest"
tar xzf "$tgz" -C "$dest" --strip-components=1
echo "{\"type\":\"result\",\"staged\":\"$dest\",\"source_commit\":\"$(git -C "$src" rev-parse --short HEAD)\"}"
