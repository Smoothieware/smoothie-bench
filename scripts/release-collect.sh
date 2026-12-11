#!/bin/bash
# Collects ni-build release binaries into the release artifact folder, writes checksums and a build manifest,
# then runs `--version` and `--help` of every binary with an isolated HOME (plan 11 S11.14 steps 5 and 6).
# Usage: scripts/release-collect.sh TARGET_DIR   (TARGET_DIR holds release/; nothing is installed anywhere)
set -euo pipefail
target=${1:?usage: release-collect.sh TARGET_DIR}
root=$(cd "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
out=/media/arthur/build/smoothie-bench-release-$version
mkdir -p "$out"
for bin in smoothie-bench smoothie-bench-sim smoothie-bench-render smoothie-bench-cli; do
    install -m 755 "$target/release/$bin" "$out/$bin"
done
(cd "$out" && sha256sum smoothie-bench smoothie-bench-sim smoothie-bench-render smoothie-bench-cli > SHA256SUMS && sha256sum -c SHA256SUMS)
firmware_pin=$(sed -n 1,5p "$root/firmware.lock" | tr '\n' ' ')
cat > "$out/MANIFEST.txt" <<MANIFEST
version: $version
built: $(date '+%Y-%m-%d %H:%M:%S')
source: working tree of $root (no commit exists yet)
firmware pin: $firmware_pin
firmware binary: not collected by this script (built by scripts/firmware-build.sh)
MANIFEST
home=$(mktemp -d /media/arthur/tmp/release-home.XXXXXX)
for bin in smoothie-bench smoothie-bench-sim smoothie-bench-render smoothie-bench-cli; do
    for flag in --version --help; do
        HOME=$home XDG_CONFIG_HOME=$home/.config XDG_DATA_HOME=$home/.local/share "$out/$bin" "$flag" > "$home/$bin$flag.txt" 2>&1 \
            && echo "ok $bin $flag" || echo "FAILED $bin $flag (exit $?)"
    done
done
rm -rf -- "$home"
echo "artifacts: $out"
