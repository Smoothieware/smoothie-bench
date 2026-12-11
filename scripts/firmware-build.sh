#!/usr/bin/env bash
# Usage: firmware-build.sh SCRATCH_DIR   (stages the firmware closure, compiles it through ni-build, writes out/firmware/)
# SCRATCH_DIR must be a fresh marked folder under /media/arthur/build. Output: out/firmware/smoothie-bench-firmware + build.json
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"; scratch="$1"
mkdir -p "$scratch"; stage="$scratch/stage"; ret="$scratch/result"
python3 -I -B "$root/firmware/tools/stage_v2_build.py" --firmware "$root/third_party/SmoothieV2" --bench-root "$root" \
  --port "$root/third_party/FreeRTOS-Kernel/portable/ThirdParty/GCC/Posix" --output "$stage"
mkdir -p "$stage/recipe"; cp "$root/firmware/recipe/build.sh" "$stage/recipe/"
inc=(); for d in "$stage"/*; do inc+=(--include "$(basename "$d")"); done
"$root/scripts/ni-build-native.sh" --root "$stage" "${inc[@]}" --out "$ret" -- bash recipe/build.sh | tee "$scratch/build.jsonl"
mkdir -p "$root/out/firmware"
cp "$ret/out/smoothie-bench-firmware" "$root/out/firmware/"; chmod +x "$root/out/firmware/smoothie-bench-firmware"
python3 -I - "$root" "$ret" "$scratch/build.jsonl" <<'PY'
import json,sys,hashlib,re
root,ret,log=sys.argv[1:4]
job=next((json.loads(l).get('job_id','') for l in open(log) if l.startswith('{') and '"job_id"' in l),'')
lock=open(root+'/firmware.lock').read()
commit=re.search(r'commit = "([0-9a-f]{40})"',lock).group(1)
rec={'smoothiev2_commit':commit,'binary_sha256':hashlib.sha256(open(root+'/out/firmware/smoothie-bench-firmware','rb').read()).hexdigest(),
     'toolchain':open(ret+'/out/toolchain.txt').read().strip().replace('\n','; '),'job_id':job,
     'staged_inventory_sha256':hashlib.sha256(open(log.rsplit('/',1)[0]+'/stage/manifest.json','rb').read()).hexdigest()}
json.dump(rec,open(root+'/out/firmware/build.json','w'),indent=2)
print(json.dumps({'type':'result','record':rec}))
PY
