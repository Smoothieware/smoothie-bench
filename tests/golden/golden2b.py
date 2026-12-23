"""Golden scenario 2, delta variant: a delta printer's bed is centred on zero and still catches the print."""

PRINT = """G28
M109 S200
G90
M82
G92 E0
G0 X-20 Y-30 F6000
G0 Z0.3 F600
G1 X20 Y-30 E1.5 F1200
G0 Z10 F600
M104 S0
"""


def run(w) -> None:
    spool_id = next(e["id"] for e in w.catalogue if e.get("for_sale") and e["kind"] == "consumable" and {"spool:1.75", "material:petg"} <= set(e.get("compat", [])))
    nozzle_id = next(e["id"] for e in w.catalogue if e["name"] == "Brass nozzle 0.6 mm")
    wanted = ["printer_delta_r120", spool_id, nozzle_id]
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()
    printer, spool, nozzle = (w.item(i) for i in wanted)
    w.put_on(spool, printer)
    w.put_on(nozzle, printer)

    def nozzle_mm():
        machine_id = w.items()[printer]["kind"]["machine"]["machine_id"]
        return next(p["nozzle_diameter_mm"] for p in w.get(f"/machines/{machine_id}")["peripherals"] if p["type"] == "extruder")

    w.wait("the fitted nozzle in the machine definition", lambda: nozzle_mm() == 0.6)
    w.check(nozzle_mm() == 0.6, "fitting a nozzle changes the printer", nozzle_mm=nozzle_mm())

    def filament():
        machine_id = w.items()[printer]["kind"]["machine"]["machine_id"]
        return next(p["spool"]["material"] for p in w.get(f"/machines/{machine_id}")["peripherals"] if p["type"] == "extruder")

    w.wait("the spool's material in the machine definition", lambda: filament() == "petg")
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    plate = w.wait("the build plate", w.pieces)[0]
    loaded = w.get(f"/sessions/{w.session()}/state")["extruders"][0]["material"]
    w.check(loaded == "petg", "the running printer prints the fitted filament", material=loaded)
    w.check(plate["origin_in_machine_mm"][0] < -50, "the plate is centred like the bed", origin=plate["origin_in_machine_mm"])
    w.connect_control()
    w.run_program("line.gcode", PRINT, 5)
    w.wait("plastic on the plate", lambda: w.pieces()[0]["volume_mm3"] > 0, 900)
    volume = w.steady("the print to finish", lambda: w.pieces()[0]["volume_mm3"])
    w.check(volume > 0.5, "the delta printer deposited onto its plate", volume_mm3=volume)
    reading = w.pieces()[0]
    w.check(not reading["milling_removed_mm3"] and reading["milling_tip_part_mm"] is None,
            "deposition offers no milling chip source", added_mm3=reading["added_mm3"])
    bounds = w.get(f"/sessions/{w.session()}/workpieces/{plate['id']}/material_bounds")
    bed = w.page.locator("[data-testid=temperature-bed]")
    w.wait("the bed temperature field", lambda: bed.is_enabled(), 300)
    cold = w.get(f"/sessions/{w.session()}/state")["extruders"][0]["bed_c"]
    bed.fill("60")
    bed.press("Tab")
    warm = w.wait("the bed to warm", lambda: (w.get(f"/sessions/{w.session()}/state")["extruders"][0]["bed_c"] or 0) > cold + 5, 900)
    w.check(warm, "the control program's bed temperature heats the simulated bed", cold_c=cold)
    w.page.select_option("[data-testid=control-override]", "50")
    w.page.click("[data-testid='macro-Lift 10 mm']")
    w.page.wait_for_timeout(3000)
    w.screenshot("delta")
    w.check(bounds["max_mm"][0] - bounds["min_mm"][0] > 35, "the whole line landed", bounds=bounds)
