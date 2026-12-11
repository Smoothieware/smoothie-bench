#!/usr/bin/env bash
# Runs inside the ni-build job from the staged root: records the toolchain, builds the firmware, collects outputs.
set -euo pipefail
out="out"
mkdir -p "$out/deps"
{
  printf 'cxx=%s\n' "$(g++ --version | head -1)"
  printf 'cc=%s\n' "$(gcc --version | head -1)"
  printf 'make=%s\n' "$(make --version | head -1)"
  printf 'uname=%s\n' "$(uname -srm)"
} > "$out/toolchain.txt"
jobs="$(nproc --ignore=2)"; [ "$jobs" -gt 16 ] && jobs=16
staged_root="$(pwd -P)"
# GCC uses this for the firmware's build-date macros. The staged sources carry the source identity.
export SOURCE_DATE_EPOCH=0
cd smoothie-sim
# Preserve debug information without recording the dispatcher job's absolute directory.
prefix_map="-ffile-prefix-map=$staged_root=."
make -f Makefile.v2 BUILD="../$out" CC="gcc $prefix_map" CXX="g++ $prefix_map" -j"$jobs" 2>&1 | tee "../$out/build.log"
cd ..
mv "$out/smoothie-sim-v2" "$out/smoothie-bench-firmware"
find "$out" -name '*.d' -exec mv -t "$out/deps" {} +
rm -rf "$out/host-objects" "$out/cxx-objects"
sha256sum "$out/smoothie-bench-firmware" > "$out/smoothie-bench-firmware.sha256"
