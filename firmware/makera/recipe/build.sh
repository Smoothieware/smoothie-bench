#!/usr/bin/env bash
# Runs inside a ni-build job, from the staged root: builds both machine families.
set -euo pipefail
jobs=$(( $(nproc) - 2 ))
(( jobs > 16 )) && jobs=16
(( jobs < 1 )) && jobs=1
for family in carvera z1; do
  make -f Makefile.makera FAMILY="$family" OUT=out -j"$jobs" -k
done
for family in carvera z1; do
  ./out/smoothie-bench-makera-$family --version
done
mkdir -p out/release
cp out/smoothie-bench-makera-carvera out/smoothie-bench-makera-z1 out/release/
rm -rf out/obj-carvera out/obj-z1
