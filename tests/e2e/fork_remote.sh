#!/usr/bin/env bash
# Native firmware smoke cycle inside a ni-build snapshot. Each job owns its
# loopback ports, fleet, machine definition and workpiece journal.
set -euo pipefail
: "${NI_BUILD_REMOTE_JOB:?Run through scripts/ni-build-native.sh}"
case "${1-}" in exact|fast|workshop|reset|blocked|recover) ;; *) exit 2 ;; esac
mkdir result
touch result/.scratch-reaper
export PYTHONPATH="$PWD"
if [[ "$1" == recover ]]; then
    cp -a saved result/session
    # Restore private fleet directory modes after snapshot transport.
    find result/session/fleet -type d -exec chmod 700 {} +
    find result/session -type f -exec chmod u+w {} +
    trap 'tail -n 20 result/session/library.log >&2' ERR
    python3 -B tests/e2e/fork_recovery.py --runtime "$PWD/bin" --ui "$PWD/ui" \
        --folder "$PWD/result/session" | tee result/recovery.jsonl
    grep -q ShutdownComplete result/session/library.log
    exit 0
fi
if [[ "$1" == workshop ]]; then
    python3 -B tests/e2e/fork_workshop.py --runtime "$PWD/bin" --ui "$PWD/ui" \
        --scratch "$PWD/result" --legacy "$PWD/legacy" | tee result/workshop.jsonl
    exit 0
fi
mode=$1
options=()
if [[ "$mode" == reset ]]; then
    mode=fast
    options+=(--reset-in-fork)
elif [[ "$mode" == blocked ]]; then
    mode=fast
    options+=(--blocked-entry)
fi
trap 'tail -n 25 result/"$mode"-*/run.log >&2' ERR
python3 -B tests/e2e/fork_cycle.py "$mode" "${options[@]}" --resolution full --runtime "$PWD/bin" \
    --firmware "$PWD/bin/smoothie-bench-firmware" --ui "$PWD/ui" --scratch "$PWD/result" \
    | tee result/events.jsonl
grep -q ShutdownComplete result/"$mode"-*/run.log
if [[ "$1" == blocked ]]; then
    grep -q 'Warning ATC_INTERFERENCE.*obstructed approach' result/"$mode"-*/run.log
    grep -q 'Warning ATC_INTERFERENCE.*back out along the entry path before cycling' result/"$mode"-*/run.log
    if grep -E 'Warning (ATC_|PROBE_)' result/"$mode"-*/run.log | grep -v 'Warning ATC_INTERFERENCE' >&2; then
        exit 1
    fi
elif grep -E 'Warning (ATC_|PROBE_)' result/"$mode"-*/run.log >&2; then
    exit 1
fi
