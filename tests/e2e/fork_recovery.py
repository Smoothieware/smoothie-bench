"""Reopen a disposable six-fork journal with its original isolated board ports."""

import argparse
import json
from pathlib import Path

from fork_workshop import library


def verify(folder, runtime, ui):
    final = json.loads((folder / "trace.jsonl").read_text().splitlines()[-1])
    assert final["label"] == "withdraw2"
    expected = final["snapshot"]
    assert expected["consumables"] and expected["workpiece"]["removed_mm3"] > 0
    with library(folder, runtime, ui, simulate="fork_pilot") as api:
        actual = api("sessions/live_fork_pilot/state")[0]
        for key in ("assemblies", "active_tool", "loaded_slot", "tip_part_mm"):
            before, after = [row["machine"]["tool"][key] for row in (expected, actual)]
            assert before == after, (key, before, after)
        for key in ("id", "removed_mm3", "milling_removed_mm3", "volume_mm3", "full_pitch_mm"):
            before, after = [row["workpiece"][key] for row in (expected, actual)]
            assert before == after, (key, before, after)
        assert actual["consumables"] == expected["consumables"], (
            actual["consumables"], expected["consumables"])
        print(json.dumps(dict(type="result", tool=actual["machine"]["tool"],
                              consumables=actual["consumables"], stock=actual["workpiece"])))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("folder", "runtime", "ui"):
        parser.add_argument("--" + arg, required=True, type=Path)
    args = parser.parse_args()
    assert (args.folder / "journals/fork_pilot/session.sbsj").is_file()
    verify(args.folder, args.runtime, args.ui)
