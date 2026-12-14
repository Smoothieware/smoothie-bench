#!/bin/bash
# Quick local preview: export the detailed models whose id contains FILTER, render them at low quality, and tile them into one sheet.
# Usage: preview.sh FILTER OUTDIR   (OUTDIR under /media/arthur/tmp/...; prints the contact sheet path)
set -eu
filter=$1; out=$2
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$out"
[ -f "$out/entries.json" ] || python3 "$here/expand_catalogue.py" "$out/entries.json" >/dev/null
rm -rf "$out/glb" "$out/png"
(cd "$here/../../ui" && bun run scripts/export_shop_models.ts "$out/entries.json" "$out/glb" "$filter" 2>&1 | grep -v normalized | tail -1)
THUMB_SAMPLES=${THUMB_SAMPLES:-24} background-run blender -b -P "$here/render_glb.py" -- "$out/glb" "$out/png" 0 1 >/dev/null 2>&1
montage "$out"/png/*.png -tile 4x -geometry 480x330+2+2 "$out/sheet.png" 2>/dev/null || montage "$out"/png/*.png -tile 4x -geometry 480x330+2+2 "$out/sheet.png"
echo "$out/sheet.png"
