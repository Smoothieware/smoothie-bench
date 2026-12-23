"""Golden scenario 117: machining inspection on a rotary fixture. A block on the 5-axis trunnion mill's C table
turns under a still tool: the part trace records the tip sweeping across the part, and sections stay fixed to the part."""
from golden115 import section
from inspect_api import survey


def run(w) -> None:
    stock_id = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_5axis_trunnion") and e.get("for_sale"))
    wanted = [mill_id, stock_id, "endmill_3mm"]
    for _ in range(2):
        w.page.click("[data-testid=workshop-add-right]")
        w.page.wait_for_timeout(800)
    w.order(wanted)
    w.open_parcels()
    mill, stock, tool = (w.item(i) for i in wanted)
    w.put_on(stock, mill)
    w.put_on(tool, mill)
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the workpiece on the table", w.pieces)[0]
    base = f"/sessions/{w.session()}/workpieces/{piece['id']}"
    w.connect_control()
    w.home()
    w.send("G90")
    w.send("G0 Z-20 F900")
    w.send("M400")
    w.settle()
    mid = (piece["bounds_min_mm"][2] + piece["bounds_max_mm"][2]) / 2
    before, cells_before = section(w, base, "z", mid, quality="settled")
    still = w.page.inner_text("[data-testid=control-position]")
    start = w.get(f"{base}/inspection/trace?limit=1")
    w.send("G0 C90 F3600")
    w.send("M400")
    w.settle()
    after_position = w.page.inner_text("[data-testid=control-position]")
    after, cells_after = section(w, base, "z", mid, quality="settled")
    seen = survey(w, base, mid, "turned block")
    xyz = lambda text: text.split(" mm")[0].split()[:6]
    w.check(xyz(still) == xyz(after_position), "the tool stood still in X, Y and Z", before=still, after=after_position)
    swept = seen["total_tip_mm"] - start["total_tip_mm"]
    w.check(swept > 5, "the part trace records the tip sweeping across the turning part", swept_mm=swept, total_tip_mm=seen["total_tip_mm"])
    w.check(cells_after == cells_before and after["first_center_mm"] == before["first_center_mm"], "a section stays fixed to the turning part",
            differing=sum(1 for a, b in zip(cells_after, cells_before) if a != b), cells=len(cells_after))
    w.check(seen["classes"]["removed"] == 0 and seen["classes"]["added"] == 0 and seen["baseline_cells"] > 0,
            "turning the table changes no material against the starting stock", classes=seen["classes"])
    w.close_computer()
    w.screenshot("turned")
