"""Golden scenario 2: buy a printer, spool, mill and cutter; print, remove the part, then machine it on the mill."""

PRINT = """G28
M109 S200
G90
M82
G92 E0
G0 Z0.3 F600
G0 X100 Y100 F6000
G1 X140 Y100 E1.5 F1200
G1 X140 Y100.4 E1.515
G1 X100 Y100.4 E3.0
G1 X100 Y100.8 E3.015
G1 X140 Y100.8 E4.5
G0 Z10 F600
M104 S0
"""
# The part is centred under the mill's resting tool (machine X150 Y150); machine Z is part z minus 60 on this mill.
CUT = "G21\nG90\nG0 Z-50\nG0 X120 Y150\nM3 S10000\nG4 S3\nG1 Z-59.9 F300\nG1 X180 F600\nG0 Z-40\nM5\n"


def run(w) -> None:
    mill_id = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis"))
    spool_id = next(e["id"] for e in w.catalogue if e.get("for_sale") and e["kind"] == "consumable" and "spool:1.75" in e.get("compat", []))
    printer_id = "printer_corexy_250"
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    wanted = [printer_id, spool_id, mill_id, "endmill_3mm"]
    w.order(wanted)
    w.open_parcels()
    printer, spool, mill, tool = (w.item(i) for i in wanted)
    w.put_on(spool, printer)
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the build plate", w.pieces)
    w.connect_control()
    w.page.click("[data-testid=preset-PLA]")
    w.wait("the temperature graph to show the target", lambda: "of 200" in (w.page.inner_text("[data-testid=temperature-graph]") if w.page.locator("[data-testid=temperature-graph]").count() else ""), 180)
    w.screenshot("temperature-graph")
    w.check(True, "a material preset heats the printer and the graph follows", caption=w.page.inner_text("[data-testid=temperature-graph]"))
    w.page.click("[data-testid=preset-Cool\\ down]")

    def deposited():
        extruders = w.get(f"/sessions/{w.session()}/state")["extruders"]
        return extruders[0]["commanded_mm3"] if extruders else 0

    w.run_program("lines.gcode", PRINT, 5)
    w.wait("the print to finish", lambda: deposited() > 4.4, 900)
    extruder_initial = w.get(f"/sessions/{w.session()}/state")["extruders"][0]["filament_initial_mm"]
    printed = w.steady("the plate to catch up", lambda: w.pieces()[0]["volume_mm3"])
    w.check(printed > 3, "plastic was deposited on the plate", volume_mm3=printed, commanded_mm3=deposited())
    w.screenshot("printing")
    w.close_computer()
    w.select(printer)
    w.page.click("[data-testid=remove-print]")
    part = w.wait("the part item", lambda: next((i for i in w.items().values() if i["catalogue_id"] == "printed_part"), None))
    w.wait("an empty plate", lambda: [p for p in w.pieces()[:1] if p["volume_mm3"] == 0])
    size = part["size_mm"]
    w.check(38 < size[0] < 43 and 0.7 < size[1] < 2 and 0.2 < size[2] < 0.5, "the part measures like the three lines", size_mm=size)
    def extruder():
        return w.get(f"/sessions/{w.session()}/state")["extruders"][0]

    left = extruder()["filament_remaining_mm"]
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the printer to stop", lambda: not w.session())
    kept = w.items()[spool]["state"]["remaining"]
    w.check(kept is not None and abs(kept - left) < 0.01 and kept < extruder_initial, "the spool remembers what the print used", remaining_mm=kept)
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the printer to run again", w.pieces)
    w.wait("the used spool to be back", lambda: abs(extruder()["filament_remaining_mm"] - kept) < 0.01, 600)
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the printer to stop again", lambda: not w.session())
    part_id = part["item_id"]
    w.put_on(tool, mill)
    w.put_on(part_id, mill)
    # A saved shape that cannot be read must be reported with its code, not replaced by a fresh block.
    saved = w.folder / "data" / "workshop_parts" / "default" / f"{part_id}.sbwp"
    good = saved.read_bytes()
    saved.write_bytes(b"not a saved shape")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the restore failure to be reported",
           lambda: "WKS_RESTORE_FAILED" in (w.page.locator("[data-testid=workshop-problem]").all_inner_texts() or [""])[0], 300)
    w.check(not w.pieces(), "no stand-in workpiece replaces an unreadable shape")
    w.screenshot("restore-failed")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to stop", lambda: not w.session())
    saved.write_bytes(good)
    # The refused request is expected to show in the browser console.
    # So is the one lookup, at power off, of the workpiece that was never made.
    w.errors[:] = [e for e in w.errors if "restore" not in e.lower() and "400" not in e and "422" not in e
                   and not ("404" in e and e.endswith(f"/workpieces/wk_{part_id}"))]
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the part on the mill", w.pieces)[0]
    w.page.wait_for_timeout(8000)
    bounds = w.get(f"/sessions/{w.session()}/workpieces/{piece['id']}/material_bounds")
    centre = [piece["origin_in_machine_mm"][k] + (bounds["min_mm"][k] + bounds["max_mm"][k]) / 2 for k in range(2)]
    w.check(abs(centre[0] - 150) < 1 and abs(centre[1] + 150) < 1, "the printed shape arrived under the mill's tool", centre_mm=centre, bounds=bounds)
    w.connect_control()
    w.home()
    w.run_program("trim.gcode", CUT, 30)
    w.wait("material to come off the print", lambda: w.pieces()[0]["removed_mm3"] > 0, 300)
    removed = w.steady("the cut to finish", lambda: w.pieces()[0]["removed_mm3"])
    # The top 0.2 mm of a 4.5 mm3, 0.3 mm tall print: about 3 mm3, and the optimized resolution may read it high.
    w.check(1.5 < removed < 12, "the top of the printed part was milled off", removed_mm3=removed)
    w.screenshot("milled")
