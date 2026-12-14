#!/usr/bin/env python3
"""Ilium progress probe of the remote thumbnail render. Usage: probe.py JOB_ID TOTAL  (state on old-ni /data/bench-shop-thumbs)."""
import json
import subprocess
import sys

job, total = sys.argv[1], int(sys.argv[2])
R = "/data/bench-shop-thumbs"
cmd = f"tail -n1 {R}/state.jsonl; ls {R}/out 2>/dev/null | wc -l; pgrep -fc 'render_blender|remote_render' ; cut -d' ' -f1 /proc/loadavg"
try:
    out = subprocess.run(["ni-ssh", "old-ni", cmd], capture_output=True, text=True, timeout=40).stdout.split("\n")
    last = json.loads(out[0]) if out[0] else {}
    done, procs, load = int(out[1]), int(out[2]), out[3]
except Exception as e:  # noqa: BLE001
    print(json.dumps({"job_id": job, "status": "running", "percent": 0, "message": f"old-ni not reachable for the thumbnail render check: {e}"[:110], "indeterminate": True}))
    sys.exit(0)
stage = last.get("stage", "?")
pct = min(100, done * 100 // total)
if stage == "done" or done >= total:
    st, msg = "done", f"Product thumbnails rendered with Blender on old-ni: {done} of {total} images"
elif procs == 0:
    st, msg = "error", f"Blender thumbnail render on old-ni stopped at {done} of {total} images without finishing"
else:
    st = "running"
    msg = f"Waiting for old-ni load to drop below 23 (now {load}) before rendering {total} thumbnails" if stage == "waiting" else f"Rendering product thumbnails with Blender on old-ni: {done} of {total}"
det = f"What: render shop product thumbnails with Blender\nWhy: the in-game shop needs a picture for each product\nNow: stage {stage}; percent = images done of {total}\nNext: copy images into ui/public/shop-thumbs"
print(json.dumps({"job_id": job, "status": st, "percent": pct, "message": msg, "details": det, "indeterminate": stage == "waiting"}))
