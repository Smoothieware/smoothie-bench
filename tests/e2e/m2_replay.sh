#!/usr/bin/env bash
# Plan 03 step 3.14 item 1: end-to-end replay. Starts smoothie-bench on an ephemeral port with the bundled mill
# definition and a recording replayed by the simulator process, reads GET /api/v1/sessions/live_<id>/state until
# the replay has been applied, and compares the stable fields with the expected JSON (snapshot id, wall time and
# pid are not compared).
#
# usage: m2_replay.sh SMOOTHIE_BENCH SMOOTHIE_BENCH_SIM RECORDING EXPECTED_JSON [--print]
#   --print  prints the stable fields as JSON (to write EXPECTED_JSON) instead of comparing.
# Output: JSON lines ({"type": "progress"|"result"|"error", ...}); exit 0 when the state matches.
set -euo pipefail
bench=$1; sim=$2; recording=$3; expected=$4; mode=${5:-compare}
root=$(cd "$(dirname "$0")/../.." && pwd)
machine=mill_3axis_300
work=$(mktemp -d "${TMPDIR:-/tmp}/sb-m2-replay.XXXXXX")
pid=""
cleanup() {
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    kill -INT "$pid" 2>/dev/null || true
    for _ in $(seq 1 50); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
    kill -KILL "$pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT
mkdir -p "$work/data/machines"
cp "$root/crates/bench_config/templates/$machine/machine.toml" "$work/data/machines/$machine.toml"
port=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
"$bench" --port "$port" --data-dir "$work/data" --simulate "$machine" --replay "$recording" \
  --simulator-binary "$sim" > "$work/server.log" 2>&1 &
pid=$!
printf '{"type": "progress", "message": "server pid %s on port %s"}\n' "$pid" "$port"
url="http://127.0.0.1:$port/api/v1/sessions/live_$machine/state"
python3 -I - "$url" "$expected" "$mode" "$work/server.log" <<'PY'
import json, sys, time, urllib.request
url, expected_path, mode, log_path = sys.argv[1:5]

def fetch():
    try:
        with urllib.request.urlopen(url, timeout=2) as r:
            return json.load(r)
    except Exception:
        return None

def stable(s):
    m = s["machine"] or {}
    check = m.get("last_check") or {}
    return {
        "machine_id": s["machine_id"],
        "session_state": s["session"]["state"],
        "boards": [{"board_id": b["board_id"], "phase": b["phase"], "dropped": b["dropped"]} for b in s["session"]["boards"]],
        "events": s["counters"]["events"],
        "axes": [{"axis_id": a["axis_id"], "position": round(a["position"], 6), "homed": a["homed"]} for a in m.get("axes", [])],
        "positions_match": check.get("positions_match"),
        "warning_codes": sorted({w["code"] for w in s["warnings"]}),
    }

deadline = time.time() + 60
last, quiet_since = None, None
while time.time() < deadline:
    s = fetch()
    if s is not None and s["counters"]["events"] > 0:
        if last is not None and s["counters"]["events"] == last["counters"]["events"]:
            quiet_since = quiet_since or time.time()
            if time.time() - quiet_since > 1.5:
                break
        else:
            quiet_since = None
        last = s
    time.sleep(0.2)
if last is None:
    log = open(log_path).read()[-3000:]
    print(json.dumps({"type": "error", "message": "no state with events before the deadline", "server_log": log}))
    sys.exit(1)
got = stable(last)
if mode == "--print":
    print(json.dumps(got, indent=2, sort_keys=True))
    sys.exit(0)
want = json.load(open(expected_path))
if got != want:
    print(json.dumps({"type": "error", "message": "state differs", "got": got, "want": want}))
    sys.exit(1)
print(json.dumps({"type": "result", "message": "replayed state matches", "events": got["events"]}))
PY
