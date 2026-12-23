#!/usr/bin/env bash
# Usage: makera-build.sh SCRATCH_DIR   (stages the Makera community firmware, compiles both machine
# families through ni-build, writes out/firmware/smoothie-bench-makera-{carvera,z1})
# SCRATCH_DIR must be a marked folder under /media/arthur/build or /media/arthur/tmp.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"; scratch="$1"
scratch="$(realpath -e -- "$scratch")"
case "$scratch" in /media/arthur/build/*|/media/arthur/tmp/*) ;; *) exit 2 ;; esac
test -f "$scratch/.scratch-reaper"
expected=$(python3 -I -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["carvera"]["commit"])' "$root/firmware.lock")
actual=$(git -C "$root/third_party/CarveraFirmware" rev-parse HEAD)
[[ "$expected" == "$actual" ]] || { echo "Makera firmware needs revision $expected" >&2; exit 1; }
scratch=$(mktemp -d "$scratch/makera.XXXXXXXX")
stage="$scratch/stage"; ret="$scratch/result"
python3 -I -B "$root/firmware/makera/tools/stage_makera.py" "$root/third_party/CarveraFirmware/src" "$stage"
inc=(); for d in "$stage"/*; do inc+=(--include "$(basename "$d")"); done
"$root/scripts/ni-build-native.sh" --root "$stage" "${inc[@]}" --out "$ret" -- bash recipe/build.sh > "$scratch/build.log" 2>&1 || {
  log=$(grep -o '"stderr": "[^"]*"' "$scratch/build.log" | cut -d'"' -f4)
  grep -E 'error:|fatal|undefined reference' "$log" | sort | uniq -c | sort -rn | head -40; exit 1; }
mkdir -p "$root/out/firmware"
for family in carvera z1; do
  cp "$ret/out/release/smoothie-bench-makera-$family" "$root/out/firmware/"
  chmod +x "$root/out/firmware/smoothie-bench-makera-$family"
done
