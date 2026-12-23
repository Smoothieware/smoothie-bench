"""Check six-fork exchange snapshots and sensor edges from fork_cycle.py."""

import argparse
import json
import math
from pathlib import Path


def verify_obstruction(folder):
    """Require the actual purchased probe to remain in its fork until the retry."""
    rows = [json.loads(line) for line in (folder / "trace.jsonl").read_text().splitlines()]
    assert [r["label"] for r in rows] == ["start", "selected", "obstructed", "probe", "returned"]
    purchases = json.loads((folder / "purchases.json").read_text())
    homes = {f"assembly:{key}": item["on_machine"]["mount"]["changer_slot"]["n"]
             for key, item in purchases.items() if "changer_slot" in item["on_machine"]["mount"]}
    assert sorted(homes.values()) == [1, 2, 3]
    last_time = -1
    for row in rows:
        label = row["label"]
        sample = row["snapshot"]
        machine = sample["machine"]
        assert machine["pose_valid"] and machine["sim_time_us"] > last_time
        last_time = machine["sim_time_us"]
        tool = machine["tool"]
        held = label == "probe"
        assert tool["loaded_slot"] == (1 if held else None)
        assert tool["active_tool"] == ("probe_tip_2mm" if held else None)
        assert tool["selected_tool_number"] == (None if label == "start" else 1)
        assert len(tool["assemblies"]) == 3
        assert {a["assembly_id"] for a in tool["assemblies"]} == set(homes)
        for assembly in tool["assemblies"]:
            home = homes[assembly["assembly_id"]]
            assert assembly["assembly_id"] == "assembly:" + assembly["workshop_item_id"]
            assert assembly["slot_id"] == f"t{home}"
            assert assembly["owner"] == ("spindle" if held and home == 1 else "pocket")
        if label == "obstructed":
            assert any(w["code"] == "ATC_INTERFERENCE" for w in sample["warnings"])
        if label != "start":
            z = 8 if label in ("obstructed", "probe") else 60
            assert math.dist(tool["tip_part_mm"], [40, -285, z]) <= 0.01
        inputs = {i["input_id"]: i for i in machine["inputs"]}
        for name, value in (("holder_present", held), ("drawbar_closed", label not in ("selected", "returned"))):
            assert inputs[name]["level"] == inputs[name]["firmware_read"] == value, (label, name)
        assert not (sample["workpiece"] or {}).get("milling_removed_mm3", 0)
    print(json.dumps(dict(type="result", path=str(folder), obstruction_recovered=True, stages=len(rows))))


def verify_trace(folder, setter_height=40, *, require_feedback=False, require_inventory=False, require_wear=False):
    rows = [json.loads(line) for line in (folder / "trace.jsonl").read_text().splitlines()]
    samples = {row["label"]: row["snapshot"] for row in rows}
    assert len(samples) == len(rows)
    times = [s["machine"]["sim_time_us"] for s in samples.values()]
    assert all(a < b for a, b in zip(times, times[1:]))
    selected = samples["selected"]["machine"]["tool"]
    assert selected["selected_tool_number"] == 1 and selected["active_tool"] is None
    expected = {"start": None, "selected": None, "probe": 1, "clear": 1, "contact": 1}
    for slot in (1, 3, 2):
        if slot != 1:
            expected.update(
                {f"seat{slot}": None, f"loaded{slot}": slot, f"setter{slot}": slot, f"cut{slot}": slot}
            )
        expected.update({f"return{slot}": slot, f"empty{slot}": None, f"withdraw{slot}": None})
    assert list(samples) == list(expected)
    removed = 0
    fitted = {None: None, 1: "probe_tip_2mm", 2: "ball_5mm_2f", 3: "endmill_3mm_2f"}
    receipts = folder / "purchases.json"
    purchases = {}
    if require_inventory and receipts.exists():
        purchases = {place["on_machine"]["mount"]["changer_slot"]["n"]: key
                     for key, place in json.loads(receipts.read_text()).items()
                     if "changer_slot" in place["on_machine"]["mount"]}
        assert set(purchases) == {1, 2, 3}
    if require_wear:
        assert purchases, "Missing workshop purchase history"
    cutters = {n: f"{fitted[n]}:assembly:{purchases[n]}" if require_wear else fitted[n] for n in (2, 3)}
    max_frame_error = 0
    requested = None
    wear = {}
    for label, sample in samples.items():
        machine = sample["machine"]
        tool = machine["tool"]
        if label == "selected":
            requested = 1
        elif label.startswith("seat"):
            requested = int(label[-1])
        assert tool["selected_tool_number"] == requested, (label, tool)
        assert machine["pose_valid"], label
        x, y, z = [axis["position"] for axis in machine["axes"]]
        # The table carries both stock and rack. Reconstruct the two frames
        # independently from the slides, including the nominal 40 mm offset.
        max_frame_error = max(max_frame_error, math.dist(tool["tip_mm"], [x, 0, z - 40]),
                              math.dist(tool["tip_part_mm"], [x, -y, z + 60]))
        assert max_frame_error <= 0.01, (label, max_frame_error)
        if label.startswith("withdraw") or label == "selected":
            assert math.dist([x, y, z], [40 + 44 * (requested - 1), 285, 0]) <= 0.01, label
        assert tool["loaded_slot"] == expected[label], (label, tool)
        assert tool["active_tool"] == fitted[expected[label]], (label, tool)
        assert tool["axis"] == [0, 0, -1], (label, tool)
        if require_inventory:
            assemblies = tool["assemblies"]
            assert len(assemblies) == 3, (label, assemblies)
            for n in (1, 2, 3):
                identity = "assembly:" + purchases[n] if purchases else f"pilot-{n}"
                assembly, = [a for a in assemblies if a["assembly_id"] == identity]
                assert assembly.get("workshop_item_id") == purchases.get(n), (label, assembly)
                assert assembly["slot_id"] == f"t{n}" and assembly["tool_id"] == fitted[n], (label, assembly)
                assert (assembly["changer_id"], assembly["spindle_id"]) == ("atc", "spindle"), (label, assembly)
                owner = "spindle" if expected[label] == n else "pocket"
                assert assembly["owner"] == owner, (label, assembly)
        if require_feedback:
            declared = sample["session"]["boards"][0]["declared"]["pins"]
            assert {"PE10", "PE11"}.issubset(declared), (label, declared)
            wires = {i["role"]: i for i in sample["driven_inputs"]}
            sensors = {sensor["input_id"]: sensor for sensor in machine["inputs"]}
            opened = label.startswith(("selected", "empty", "seat", "withdraw"))
            for name, active in (("drawbar_closed", not opened), ("holder_present", expected[label] is not None)):
                role, pin = ("tool_present", "PE10") if name == "holder_present" else ("tool_clamped", "PE11")
                wire = wires[role]
                assert wire["source"] == "model" and wire["pin"] == pin, (label, wire)
                assert wire["level"] == int(active), (label, wire)
                sensor = sensors[name]
                assert sensor["active"] == active and sensor["level"] == active, (label, sensor)
                assert sensor["firmware_read"] == active, (label, sensor)
            present = wires["tool_present"]["since_sim_time_us"]
            closed = wires["tool_clamped"]["since_sim_time_us"]
            if label.startswith("empty"):
                assert present - closed == 50_000, (label, present, closed)
            if label == "probe" or label.startswith("loaded"):
                assert present == closed, (label, present, closed)
            changer, = [p for p in machine["peripherals"] if p["peripheral_id"] == "atc"]
            assert changer["is_on"] == opened and changer["value"] == float(opened), (label, changer)
        board, = sample["session"]["boards"]
        assert not board["uncertain"] and board["dropped"] == 0, (label, board)
        if label.startswith(("return", "seat", "loaded", "empty")) or label == "probe":
            slot = 1 if label == "probe" else int(label[-1])
            point = [40 + 44 * (slot - 1), -285, 8]
            assert math.dist(tool["tip_part_mm"], point) <= 0.01, (label, tool)
        volume = (sample["workpiece"] or {}).get("milling_removed_mm3", 0)
        if label.startswith("cut"):
            assert volume > removed, label
        else:
            assert volume == removed, label
        removed = volume
        used = {c["id"]: c["used"] for c in sample["consumables"] if c["kind"] == "cutter"}
        assert math.isclose(sum(used.values()), removed, abs_tol=1e-6), (label, used, removed)
        if require_wear:
            for n, key in cutters.items():
                delta = used.get(key, 0) - wear.get(key, 0)
                assert delta > 0 if label == f"cut{n}" else delta == 0, (label, key, delta)
            wear = used
        if label == "cut3":
            assert set(used) == {cutters[3]}
    assert set(used) == set(cutters.values())
    assert math.isclose(used[cutters[3]], samples["cut3"]["workpiece"]["milling_removed_mm3"])
    history = json.loads((folder / "contacts.json").read_text())
    assert history["pacing_mode"] == "lockstep"
    events = [row for row in history["items"] if row["source"] != "endstop"]
    expected_edges = [
        (sensor, edge) for sensor in ("touch_probe", "tool_setter", "tool_setter") for edge in (True, False)
    ]
    assert [(e["probe_id"], e["is_contact"]) for e in events] == expected_edges
    for index, label in enumerate(("contact", "setter3", "setter2")):
        down, up = events[index * 2 : index * 2 + 2]
        assert down["sim_time_us"] <= samples[label]["machine"]["sim_time_us"] < up["sim_time_us"]
        point = [150, -150, 4] if index == 0 else [22, -150, setter_height]
        assert math.dist(down["position_mm"], point) <= 0.01, down
        if index == 0:
            assert down["body_id"] == "fork_stock"
    print(
        json.dumps(
            dict(
                type="result",
                path=str(folder),
                stages=len(samples),
                max_frame_error_mm=max_frame_error,
                removed_mm3=removed,
                cutter_use_mm3=used,
                edges=len(events),
            )
        )
    )
    return samples


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, nargs="+")
    parser.add_argument("--setter-height", type=int, choices=(40, 41), default=40,
                        help="Expected pad height in mm. Use 41 for archived pre-correction runs.")
    parser.add_argument("--require-feedback", action="store_true")
    parser.add_argument("--require-inventory", action="store_true")
    parser.add_argument("--require-wear", action="store_true")
    args = parser.parse_args()
    runs = [verify_trace(folder, args.setter_height, require_feedback=args.require_feedback,
                         require_inventory=args.require_inventory or args.require_wear,
                         require_wear=args.require_wear) for folder in args.folder]
    for run in runs[1:]:
        for key in runs[0]:
            a, b = [s[key]["machine"]["tool"] for s in (runs[0], run)]
            assert a["active_tool"] == b["active_tool"], key
            assert math.dist(a["tip_part_mm"], b["tip_part_mm"]) <= 0.01, (key, a, b)
