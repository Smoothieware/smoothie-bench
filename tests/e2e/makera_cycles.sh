#!/usr/bin/env bash
# Remote side of scripts/makera-test.sh. Keep each case on a fresh card.
set -eu
: "${NI_BUILD_REMOTE_JOB:?Run through scripts/makera-test.sh}"
mkdir scratch
export TMPDIR="$PWD/scratch"
echo "$$ $(cat /proc/sys/kernel/random/boot_id) $(cut -d' ' -f22 /proc/$$/stat)" > scratch/identity
if (( !$# )); then
    set -- console launcher carvera_air z1 z1_pro a1s a1s_atc carvera_0 carvera_90
fi
failed=0
for name; do
    echo "{\"type\":\"progress\",\"case\":\"$name\"}"
    case "$name" in
        console) python3 -I tests/e2e/makera_console.py --scratch "$TMPDIR" || failed=1 ;;
        launcher) bin/makera_check || failed=1 ;;
        *)
            args=(--template "makera_$name")
            case "$name" in
                carvera_0|carvera_90) args=(--template makera_carvera --cut "${name#carvera_}") ;;
            esac
            port=$(python3 -I -c 'import secrets; print(30000+secrets.randbelow(20000))')
            python3 -I tests/e2e/makera_machine.py --bin-dir "$PWD/bin" --scratch "$TMPDIR" \
                --port "$port" "${args[@]}" || failed=1
            ;;
    esac
done
exit "$failed"
