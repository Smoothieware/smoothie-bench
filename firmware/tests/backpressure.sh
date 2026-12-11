#!/usr/bin/env bash
# Usage: bash firmware/tests/backpressure.sh ring|socket MARKED_BUILD_DIRECTORY
# Verifies a four-axis staged pressure fixture with one clamp enabled and disabled.
set -euo pipefail
cd "$(dirname "$0")/../.."
if [[ $# -ne 2 || ( "$1" != ring && "$1" != socket ) ]]; then
    printf '%s\n' '{"type":"error","message":"Specify ring or socket and a marked build scratch directory"}' >&2
    exit 2
fi
fixture="$1"
scratch=$(realpath -e "$2")
if [[ "$scratch" != /media/arthur/build/smoothie-bench-* || ! -f "$scratch/.scratch-reaper" ]] ||
   [[ "$(findmnt -T "$scratch" -n -o TARGET)" != /media/arthur/build ]]; then
    printf '%s\n' '{"type":"error","message":"Expected marked scratch on the build disk"}' >&2
    exit 2
fi
work="$scratch/$fixture-pressure"
mkdir "$work"
export CARGO_TARGET_DIR="$work/target"
NI_BUILD_CACHE=off NI_BUILD_PRIVATE_RAM=off NI_BUILD_RETURN=all \
    cargo test --locked -p bench_boards --test runtime --no-run -j 4 > "$work/harness.log" 2>&1
shopt -s nullglob
harnesses=()
for path in "$CARGO_TARGET_DIR"/debug/deps/runtime-*; do
    if [[ -f "$path" && -x "$path" ]]; then harnesses+=("$path"); fi
done
if [[ ${#harnesses[@]} != 1 ]]; then
    printf '%s\n' '{"type":"error","message":"Expected one runtime test executable"}' >&2
    exit 2
fi

run_variant() {
    local variant="$1" define="$2"
    local root="$work/$variant"
    local stage="$root/stage"
    mkdir "$root"
    python3 -I -B firmware/tools/stage_v2_build.py --firmware "$PWD/third_party/SmoothieV2" \
        --bench-root "$PWD" --port "$PWD/third_party/FreeRTOS-Kernel/portable/ThirdParty/GCC/Posix" --output "$stage"
    if [[ "$fixture" == ring ]]; then
        # Modify only the staged source. The production artifact keeps its full ring
        # and immediate drain. Release the first two delays at their band boundary.
        python3 -I -B - "$stage/firmware_host/v2_bench_stream.cpp" <<'PY'
from pathlib import Path
import sys

path = Path(sys.argv[1])
source = path.read_text()
size = "constexpr std::size_t ring_size = 1u << 16;"
anchor = "    const auto occupancy_before_drain = ring_occupancy();"
assert source.count(size) == source.count(anchor) == 1
source = source.replace(size, "constexpr std::size_t ring_size = 1u << 10;")
path.write_text(source.replace(anchor, anchor + """
    static unsigned drain_delay = 0;
    static std::uint64_t drain_resume_tick = 0;
    if (drain_delay < 3) {
        if (drain_resume_tick == 0 && occupancy_before_drain >= 8
            && pace_limit.load() > static_cast<double>(now_us) + 500000.0) {
            drain_resume_tick = tick + pdMS_TO_TICKS(400);
        }
        if (drain_resume_tick != 0) {
            const auto boundary = ring_size * (drain_delay + 1) / 4;
            if (tick < drain_resume_tick && (drain_delay == 2 || occupancy_before_drain < boundary)) return;
            ++drain_delay;
            drain_resume_tick = 0;
        }
    }
"""))
PY
    else
        python3 -I -B - "$stage/firmware_host" <<'PY'
from pathlib import Path
import sys

host = Path(sys.argv[1])
stream = host / "v2_bench_stream.cpp"
source = stream.read_text()
ring = "constexpr std::size_t ring_size = 1u << 16;"
assert source.count(ring) == 1
stream.write_text(source.replace(ring, "constexpr std::size_t ring_size = 1u << 10;") + """
extern "C" bool v2_bench_test_socket_blocked()
{
    return send_blocked.load(std::memory_order_relaxed);
}
""")
timer = host / "v2_host_timer_driver.cpp"
source = timer.read_text()
declaration = 'extern "C" double sim_v2_timer_now_us();'
clamp = '        if (v2_bench_ring_high())'
assert source.count(declaration) == source.count(clamp) == 1
source = source.replace(declaration, 'extern "C" bool v2_bench_test_socket_blocked();\n' + declaration)
timer.write_text(source.replace(clamp, """
        // A delayed synthetic timer tick, synchronized with the first unsent packet.
        if (limit > current + 250000.0 && v2_bench_test_socket_blocked()) target = current + 250000.0;
""" + clamp))
PY
    fi
    mkdir "$stage/recipe"
    cp firmware/recipe/build.sh "$stage/recipe/"
    sed -i "s/CXX=\"g++ /CXX=\"g++ $define /" "$stage/recipe/build.sh"
    local inputs=()
    for input in "$stage"/*; do inputs+=(--include "${input##*/}"); done
    scripts/ni-build-native.sh --root "$stage" "${inputs[@]}" --out "$root/output" -- bash recipe/build.sh \
        > "$root/build.jsonl" 2> "$root/build.stderr"
    local firmware="$root/output/out/smoothie-bench-firmware"
    chmod u+x "$firmware"
    local status=0
    BENCH_FIRMWARE="$firmware" TMPDIR="$root" "${harnesses[0]}" \
        --ignored --exact four_axis_backpressure_preserves_every_step --nocapture > "$root/runtime.log" 2>&1 || status=$?
    printf '{"type":"result","variant":"%s","test_exit":%s}\n' "$variant" "$status"
    if [[ "$variant" == enabled ]]; then
        [[ "$status" == 0 ]]
        if [[ "$fixture" == ring ]]; then
            rg -q '^four-axis-wide: ring_bands=\[true, true, true, true\]' "$root/runtime.log"
        fi
    else
        [[ "$status" == 101 ]]
        rg -q 'ring_peak=1024 dropped=true' "$root/runtime.log"
        if [[ "$fixture" == socket ]]; then
            rg -q '^four-axis-stalled: .*ring_peak=1024 dropped=true' "$root/runtime.log"
            rg -q '^four-axis-stalled: lost records' "$root/runtime.log"
        else
            rg -q 'lost records' "$root/runtime.log"
        fi
    fi
}

run_variant enabled ''
if [[ "$fixture" == ring ]]; then
    run_variant disabled '-DSMOOTHIE_BENCH_TEST_NO_RING_CLAMP'
else
    run_variant disabled '-DSMOOTHIE_BENCH_TEST_NO_SOCKET_CLAMP'
fi
