"""Golden scenario 116: machining inspection on a moving bed. A bed-slinger printer (the bed carries the part in Y)
lays an L of two lines; the part trace, sections and starting-stock comparison must read in part coordinates."""
from inspect_api import survey

PRINT = """G28
M109 S200
G90
M82
G92 E0
G0 Z0.3 F600
G0 X90 Y90 F6000
G1 X90 Y120 E1.2 F1200
G1 X120 Y120 E2.4
G0 Z10 F600
M104 S0
"""


def run(w) -> None:
    spool_id = next(e["id"] for e in w.catalogue if e.get("for_sale") and e["kind"] == "consumable" and "spool:1.75" in e.get("compat", []))
    wanted = ["printer_bedslinger_220", spool_id]
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()
    printer, spool = (w.item(i) for i in wanted)
    w.put_on(spool, printer)
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    plate = w.wait("the build plate", w.pieces)[0]
    w.connect_control()
    w.run_program("ell.gcode", PRINT, 5)
    w.wait("plastic on the plate", lambda: w.pieces()[0]["volume_mm3"] > 0, 900)
    volume = w.steady("the print to finish", lambda: w.pieces()[0]["volume_mm3"])
    w.check(volume > 1, "the bed slinger deposited onto its moving bed", volume_mm3=volume)
    base = f"/sessions/{w.session()}/workpieces/{plate['id']}"
    bounds = w.get(f"{base}/material_bounds")
    size = [bounds["max_mm"][k] - bounds["min_mm"][k] for k in range(3)]
    # Material lands as an L of two 30 mm lines in the part frame, though the nozzle never moved in Y.
    w.check(all(28 < size[k] < 33 for k in (0, 1)) and size[2] < 0.6, "the print is an L in part coordinates", size_mm=size)
    seen = survey(w, base, (bounds["min_mm"][2] + bounds["max_mm"][2]) / 2, "bed slinger print")
    w.check(seen["baseline_cells"] == 0 and seen["classes"]["added"] == seen["section_cells"] > 0 and seen["classes"]["removed"] == 0,
            "the print shows as added material over an empty plate", classes=seen["classes"])
    lay = [r for r in seen["trace"]["records"] if r["category"] == "extruding" and not r["dwell"]]
    w.check(bool(lay), "the part trace records the extruding moves", kinds=seen["trace_kinds"])
    records = seen["trace"]["records"]
    t_first, t_last = min(r["t0_us"] for r in lay), max(r["t1_us"] for r in lay)
    window = [r for r in records if t_first - 3_000_000 <= r["t0_us"] <= t_last + 3_000_000]
    by_kind = {}
    for r in window:
        length = sum((a - b) ** 2 for a, b in zip(r["to_mm"], r["from_mm"])) ** 0.5
        entry = by_kind.setdefault(f'{r["category"]}{"/dwell" if r["dwell"] else ""}', [0, 0.0])
        entry[0] += 1
        entry[1] += length
    w.check(True, "trace records around the print", by_kind=by_kind, extruding=[(r["t0_us"], r["t1_us"], r["from_mm"], r["to_mm"]) for r in lay][:12],
            around=[(r["category"], r["t0_us"], r["t1_us"], [round(v, 2) for v in r["from_mm"]], [round(v, 2) for v in r["to_mm"]]) for r in window if r["t1_us"] > r["t0_us"]][:40])
    span = lambda k: max(max(r["from_mm"][k], r["to_mm"][k]) for r in lay) - min(min(r["from_mm"][k], r["to_mm"][k]) for r in lay)
    travel = sum(sum((a - b) ** 2 for a, b in zip(r["to_mm"], r["from_mm"])) ** 0.5 for r in lay)
    # Part-frame trace follows the L (30 + 30 mm of extruding) along both axes, not the nozzle's machine-frame X-only path.
    w.check(28 < span(0) < 33 and 28 < span(1) < 33 and 55 < travel < 65, "the extruding trace draws the L in part coordinates",
            span_x_mm=span(0), span_y_mm=span(1), extruding_mm=travel)
    inside = sum(1 for r in lay for p in (r["from_mm"], r["to_mm"])
                 if all(bounds["min_mm"][k] - 1 <= p[k] <= bounds["max_mm"][k] + 1 for k in (0, 1)))
    w.check(inside == 2 * len(lay), "every extruding point lies over the deposited material", inside=inside, points=2 * len(lay))
    w.close_computer()
    w.screenshot("bed-slinger-inspected")
