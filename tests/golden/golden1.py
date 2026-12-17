"""Golden scenario 1: buy mill, vise, stock and tool; clamp, load, zero, cut, remove the part."""


def run(w) -> None:
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    stock_id = "stock_aluminum_6061_block_100_x_100_x_20"
    vbit_id = next(e["id"] for e in w.catalogue if e.get("sim_tool") == "vbit_90deg")
    wanted = [mill_id, "vise_machine_100_mm", stock_id, "endmill_3mm", vbit_id]
    w.order(wanted)
    w.open_parcels()
    mill, vise, stock, tool, vbit = (w.item(i) for i in wanted)
    for part in (vise, stock, tool):
        w.put_on(part, mill)
    w.hold(mill, stock, "resting")
    w.select(mill)
    w.wait("resting stock on a mill to be marked loose", lambda: w.page.is_visible(f"[data-testid=loose-{stock}]"), 120)
    w.screenshot("loose")
    w.hold(mill, stock, "vised")
    w.select(mill)
    w.check(w.items()[stock]["state"]["hold"] == "vised", "the stock is held in the vise")
    w.wait("held stock to lose the mark", lambda: not w.page.is_visible(f"[data-testid=loose-{stock}]"), 120)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the workpiece", w.pieces)[0]
    # The stock stands beside the resting tool; on this mill machine X is part x and machine Y is minus part y.
    corner_x, corner_y = piece["origin_in_machine_mm"][0], -piece["origin_in_machine_mm"][1] - 50
    w.select(mill)
    before = w.pieces()[0]["origin_in_machine_mm"]
    w.page.click(f"[data-testid=place-x-plus-{stock}]")
    w.wait("the stock to shift", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0] - 10) < 1e-6, 120)
    w.page.click(f"[data-testid=place-x-minus-{stock}]")
    w.wait("the stock to shift back", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0]) < 1e-6, 120)
    w.check(True, "stock on a running machine shifts on its table", origin=before)
    field = w.page.locator(f"[data-testid=exact-x-{stock}]")
    w.wait("the typed field to show the stock back", lambda: field.input_value() == "0", 120)
    w.page.fill(f"[data-testid=exact-x-{stock}]", "7.5")
    w.page.click(f"[data-testid=exact-set-{stock}]")
    w.wait("the stock to go to the typed X", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0] - 7.5) < 1e-6, 120)
    w.wait("the screen to know the typed X", lambda: w.items()[stock]["state"]["table_placement"]["shift_x_mm"] == 7.5, 120)
    w.page.wait_for_timeout(5000)
    w.page.fill(f"[data-testid=exact-x-{stock}]", "0")
    w.page.click(f"[data-testid=exact-set-{stock}]")
    w.wait("the stock to return", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0]) < 1e-6, 120)
    w.check(True, "typed offsets place stock exactly")
    w.page.focus(f"[data-testid=place-x-plus-{stock}]")
    w.page.keyboard.press("ArrowRight")
    w.wait("the 1 mm key shift", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0] - 1) < 1e-6, 120)
    w.page.keyboard.press("ArrowLeft")
    w.wait("the key shift back", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0]) < 1e-6, 120)
    w.check(True, "arrow keys shift the stock by 1 mm")
    size = w.pieces()[0]["bounds_max_mm"]
    for turned in (1, 2, 3, 4):
        epoch = w.pieces()[0]["epoch"]
        w.page.click(f"[data-testid=place-turn-{stock}]")
        w.wait("the stock to turn", lambda: w.pieces() and w.pieces()[0]["epoch"] > epoch, 300)
        w.page.wait_for_timeout(1500)
        if turned == 1:
            first = w.pieces()[0]["bounds_max_mm"]
            w.check(abs(first[0] - size[1]) < 0.5 and abs(first[1] - size[0]) < 0.5, "a quarter turn swaps the stock's width and depth", before=size, after=first)
    w.check(abs(w.pieces()[0]["bounds_max_mm"][0] - size[0]) < 0.5, "four quarter turns bring the stock back")
    w.page.click(f"[data-testid=place-x-plus-{stock}]")
    w.wait("the stock to shift", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0] - 10) < 1e-6, 120)
    seen = len(w.errors)
    for on in (False, True):
        w.select(mill)
        w.page.click("[data-testid=item-power]")
        w.wait("the mill to switch", lambda: w.items()[mill]["state"]["powered"] == on and bool(w.pieces() if w.session() else []) == on, 600)
        w.page.wait_for_timeout(5000)
    # While the board is deliberately off, the control panel's own socket to it is refused: that is the board being off, not a fault.
    w.errors[seen:] = [e for e in w.errors[seen:] if "ERR_CONNECTION_REFUSED" not in e]
    w.wait("the stock back where it was left", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0] - 10) < 1e-6, 120)
    w.check(True, "a nudge is remembered across switching off and on")
    w.select(mill)
    w.page.click(f"[data-testid=place-x-minus-{stock}]")
    w.wait("the stock to shift back", lambda: abs(w.pieces()[0]["origin_in_machine_mm"][0] - before[0]) < 1e-6, 120)
    w.connect_control()
    w.home()
    for line in ("G90", "G0 Z-30 F900", f"G0 X{corner_x:.2f} Y{corner_y:.2f} F3000", "M400"):
        w.send(line)
    w.settle()
    w.send("G10 L20 P1 X0 Y0")
    w.send("G0 Z-40 F600")
    w.settle()
    w.send("G10 L20 P1 Z0")
    w.settle()
    w.run_program("slot.gcode", "G21\nG90\nG0 Z5\nG0 X-8 Y0\nM3 S10000\nG4 S3\nG1 Z-1 F600\nG1 X30 F600\nG0 Z5\nM5\n", 5)
    w.wait("the cut to start", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0) > 0, 600)
    w.steady("the cut to finish", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0))
    removed = w.pieces()[0]["removed_mm3"]
    # A 3 mm cutter, 1 mm deep, 30 mm into the block: about 91 mm3.
    w.check(75 < removed < 110, "the slot was cut with the fitted 3 mm cutter", removed_mm3=removed)
    w.screenshot("control")
    codes = [warning.get("code") for warning in w.get(f"/sessions/{w.session()}/state").get("warnings", [])]
    w.check(not {"MILL_CUT_WITHOUT_SPINDLE", "PROBE_CRASH", "WKS_PART_NOT_HELD"} & set(codes), "nothing crashed or cut with the spindle off", warnings=codes)
    w.close_computer()
    w.select(mill)
    w.page.click(f"[data-testid=takeoff-{tool}]")
    w.wait("the end mill to come off", lambda: "on_machine" not in w.items()[tool]["location"])
    w.put_on(vbit, mill)
    w.wait("the V-bit in the spindle", lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["active_tool"] == "vbit_90deg")
    w.select(mill)
    w.hold(mill, stock, "resting")
    w.select(mill)
    w.page.wait_for_timeout(1500)
    w.connect_control()
    w.run_program("groove.gcode", "G21\nG90\nG0 Z5\nG0 X-8 Y15\nM3 S10000\nG4 S3\nG1 Z-1 F600\nG1 X30 F600\nG0 Z5\nM5\n", 5)
    w.wait("the groove to start", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0) > removed + 1, 600)
    total = w.steady("the groove to finish", lambda: (w.pieces() or [{}])[0].get("removed_mm3", 0))
    # A 90 degree V with a 0.2 mm flat, 1 mm deep, 30 mm into the block: about 36 mm3, far less than the flat cutter.
    codes = [warning.get("code") for warning in w.get(f"/sessions/{w.session()}/state").get("warnings", [])]
    w.check("WKS_PART_NOT_HELD" in codes, "cutting after the part was loosened warns that nothing holds it", warnings=codes)
    w.check(25 < total - removed < 55, "the V-bit cut its own narrower groove", removed_mm3=total - removed)
    w.close_computer()
    w.select(mill)
    w.screenshot("cut")
    w.page.click(f"[data-testid=takeoff-{stock}]")
    w.wait("the part to leave the machine", lambda: not w.pieces())
    w.check("surface" in w.items()[stock]["location"], "the finished part is back on a bench", location=w.items()[stock]["location"])
