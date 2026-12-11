#!/usr/bin/env bash
# Usage: refresh-event-expectations.sh LOGFILE
# Rewrites fixtures/expected/fw_*.events.json from the `EXPECTED <name> <json>` lines that the fixtures test prints
# (cargo test -p bench_ingest --test fixtures expected_events -- --nocapture, run through ni-build; LOGFILE is its output).
set -euo pipefail
cd "$(dirname "$0")/.."
python3 -I - "$1" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    if line.startswith("EXPECTED "):
        _, name, body = line.rstrip("\n").split(" ", 2)
        open(f"fixtures/expected/{name}.events.json", "w").write(json.dumps(json.loads(body), indent=2, sort_keys=True) + "\n")
        print(f"wrote fixtures/expected/{name}.events.json")
PY
