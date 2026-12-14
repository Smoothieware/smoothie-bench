#!/bin/bash
# Runs on ni-vm: waits until the 1-minute load is below 23 (half of 46 cores), then renders SHARDS shards at low priority.
# Usage: remote_render.sh WORKDIR ENTRIES.json SHARDS      Writes WORKDIR/state.jsonl and WORKDIR/out/*.png
set -u
dir=$1; entries=$2; shards=$3
state=$dir/state.jsonl
mkdir -p "$dir/out"
echo "{\"type\":\"progress\",\"stage\":\"waiting\",\"at\":\"$(date '+%Y-%m-%d %H:%M:%S')\"}" >> "$state"
while true; do
  load=$(cut -d' ' -f1 /proc/loadavg)
  if awk "BEGIN{exit !($load < 23)}"; then break; fi
  sleep 300
done
echo "{\"type\":\"progress\",\"stage\":\"admitted\",\"load\":$load,\"at\":\"$(date '+%Y-%m-%d %H:%M:%S')\"}" >> "$state"
for ((i = 0; i < shards; i++)); do
  nice -n 15 ionice -c3 blender -b -P "$dir/render_blender.py" -- "$entries" "$dir/out" "$i" "$shards" >> "$dir/shard$i.log" 2>&1 &
done
wait
echo "{\"type\":\"result\",\"stage\":\"done\",\"count\":$(ls "$dir/out" | wc -l),\"at\":\"$(date '+%Y-%m-%d %H:%M:%S')\"}" >> "$state"
