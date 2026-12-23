"""Inspection API helpers shared by golden scenarios: a section across the material, the per-point starting-stock
comparison of its cells and the part trace, all read-only."""
import json

from golden115 import raw, section


def survey(w, base: str, z: float, label: str) -> dict:
    """Section at part z, compared with the starting stock point by point, plus the trace totals."""
    now, ids = section(w, base, "z", z, quality="settled")
    _, was = section(w, base, "z", z, source="baseline", quality="settled")
    points = []
    for index, (a, b) in enumerate(zip(ids, was)):
        if a or b:
            col, row = index % now["width"], index // now["width"]
            points.append([now["first_center_mm"][k] + col * now["step_u_mm"][k] + row * now["step_v_mm"][k] for k in range(3)])
    points = points[:8192]
    request = {"epoch": now["epoch"], "reset_op": now["reset_op"], "cutoff_op": now["cutoff_op"], "serial": 1, "revision": 0, "points": points}
    classes = []
    if points:  # an all-air plane in both has nothing to compare
        status, _, body = raw(w, f"{base}/inspection/classification", "POST", json.dumps(request).encode())
        w.check(status == 200, f"{label}: the starting-stock comparison answers", status=status, body=body[:200].decode(errors="replace"))
        classes = json.loads(body)["classes"]
    counts = {"added": sum(1 for b, a in classes if not b and a), "removed": sum(1 for b, a in classes if b and not a),
              "kept": sum(1 for b, a in classes if b and a and b == a), "changed": sum(1 for b, a in classes if b and a and b != a)}
    # Every page, oldest first: one page holds at most 4096 records.
    trace, after = None, None
    while True:
        status, _, body = raw(w, f"{base}/inspection/trace?limit=4096" + (f"&after={after}" if after is not None else "&after=0"))
        page = json.loads(body)
        if trace is None:
            trace = page
        else:
            trace["records"] += page["records"]
            trace.update({k: page[k] for k in ("total_tip_mm", "elapsed_us", "next_sequence")})
        if not page["records"]:
            break
        after = page["records"][-1]["sequence"]
    kinds = sorted({r["category"] for r in trace["records"]})
    result = {"z_mm": now["coordinate_mm"], "spacing_mm": now["spacing_mm"], "cell_mm2": now["spacing_mm"] ** 2,
              "section_cells": sum(1 for a in ids if a), "baseline_cells": sum(1 for b in was if b), "classes": counts,
              "trace_kinds": kinds, "trace_records": len(trace["records"]), "trace_gap": trace["gap"],
              "total_tip_mm": trace["total_tip_mm"], "elapsed_s": trace["elapsed_us"] / 1e6, "trace": trace}
    w.check(True, f"{label}: inspection survey", **{k: v for k, v in result.items() if k != "trace"})
    return result
