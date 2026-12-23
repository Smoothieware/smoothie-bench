#!/usr/bin/env bash
# Usage: scripts/makera-test.sh SCRATCH_DIR RELEASE_BIN_DIR [case ...]
# Stages only returned binaries and test inputs. All simulation runs inside the native ni-build job.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
scratch="$(realpath -e -- "$1")"
case "$scratch" in /media/arthur/build/*|/media/arthur/tmp/*) ;; *) exit 2 ;; esac
test -f "$scratch/.scratch-reaper"
bin="$(realpath -e -- "$2")"
shift 2
job=$(mktemp -d "$scratch/cycles.XXXXXXXX")
stage="$job/input"
mkdir -p "$stage"/{bin,out/firmware,tests/e2e,crates/bench_config/templates}
cp "$bin"/smoothie-bench{,-sim} "$bin/examples/makera_check" "$stage/bin/"
cp "$root/out/firmware"/smoothie-bench-{firmware,makera-carvera,makera-z1} "$stage/out/firmware/"
cp "$root/tests/e2e"/makera_{console.py,machine.py,cycles.sh} "$stage/tests/e2e/"
cp -r "$root/crates/bench_config/templates"/makera_* "$stage/crates/bench_config/templates/"
"$root/scripts/ni-build-native.sh" --root "$stage" --include bin --include out --include tests --include crates \
    --out "$job/result" -- bash tests/e2e/makera_cycles.sh "$@"
