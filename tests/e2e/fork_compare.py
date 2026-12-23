"""Compare saved six-fork board runs, keeping program and physical evidence separate."""

import argparse
import json
import math
import re
from pathlib import Path

from fork_profile import surface, verify
from fork_trace import verify_trace


def commands(folder):
    rows = [json.loads(line) for line in (folder / "board.jsonl").read_text().splitlines()]
    program = [r["cmd"] for r in rows if "cmd" in r]
    exchange = [cmd for cmd in program if cmd.startswith(("M6 ", "M64", "M65"))]
    assert exchange == ["M64", "M6 T1", "M65", "M64", "M6 T3", "M65", "M64", "M6 T2", "M65", "M64"]
    readings = []
    for row in rows:
        if row.get("cmd", "").startswith("G38.2"):
            contact = re.search(r"\[PRB:[^,]+,[^,]+,([-0-9.]+):1\]", row["reply"])
            assert contact, row
            readings.append(float(contact[1]))
    centre, flat, ball = readings
    expected = [centre - 1 + (setter + 20) - 1 for setter in (flat, ball)]
    plunges = [float(cmd.split()[2][1:]) for cmd in program if cmd.startswith("G53 G1 Z")]
    assert all(abs(a - b) <= 0.0005 for a, b in zip(expected, plunges, strict=True))
    return readings, plunges, program


def measure(folder):
    samples = verify_trace(folder, require_inventory=True, require_feedback=True, require_wear=True)
    verify(folder)
    readings, plunges, program = commands(folder)
    start, end = samples["start"], samples["withdraw2"]
    seconds = (end["wall_time_ms"] - start["wall_time_ms"]) / 1000
    simulated = (end["sim_time_us"] - start["sim_time_us"]) / 1e6
    assert seconds > 0 and simulated > 0
    counters = {key: end["counters"][key] - start["counters"][key]
                for key in ("events", "segments", "grants", "dropped")}
    assert counters["dropped"] == 0
    edges = {}
    for label, sample in samples.items():
        if label == "probe" or label.startswith(("empty", "loaded")):
            edges[label] = {i["role"]: i["since_sim_time_us"] for i in sample["driven_inputs"]
                            if i["role"] in ("tool_present", "tool_clamped")}
        if label.startswith("cut"):
            spindle, = [p for p in sample["machine"]["peripherals"] if p["kind"] == "spindle"]
            assert spindle["spindle"]["cutting_ready"] and spindle["value"] > 0, label
    print(json.dumps(dict(type="result", path=str(folder), board_probe_z_mm=readings,
                          programmed_z_mm=plunges, elapsed_wall_s=seconds, simulated_s=simulated,
                          speed_ratio=simulated / seconds, counters=counters, edges_us=edges,
                          peak_sampled_stock_bytes=max((s["workpiece"] or {}).get("memory_bytes", 0)
                                                       for s in samples.values()))))
    return samples, program


def compare(left, right):
    a, first = measure(left)
    b, second = measure(right)
    differences = [(x, y) for x, y in zip(first, second, strict=True) if x != y]
    assert all(x.startswith("G53 G1 Z") and y.startswith("G53 G1 Z") for x, y in differences), differences
    for label in a:
        x, y = [s[label]["machine"]["tool"] for s in (a, b)]
        assert x["assemblies"] == y["assemblies"], label
        assert math.dist(x["tip_part_mm"], y["tip_part_mm"]) <= 0.01, label
    for slot in (3, 2):
        x, y = [surface(json.loads((p / f"section{slot}.json").read_text())) for p in (left, right)]
        assert x.keys() == y.keys()
        delta = max(abs(x[k] - y[k]) for k in x)
        assert delta <= 0.1 + 1e-6
        print(json.dumps(dict(type="result", after_slot=slot, max_section_difference_mm=delta)))
    stocks = [s["withdraw2"]["workpiece"] for s in (a, b)]
    print(json.dumps(dict(type="summary", paths=[str(left), str(right)], command_differences=differences,
                          identical_stock_checksum=stocks[0]["checksum"] == stocks[1]["checksum"],
                          volume_difference_mm3=stocks[0]["removed_mm3"] - stocks[1]["removed_mm3"])))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("left", type=Path)
    parser.add_argument("right", type=Path)
    args = parser.parse_args()
    compare(args.left, args.right)
