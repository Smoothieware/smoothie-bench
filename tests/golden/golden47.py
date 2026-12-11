"""Golden scenario 47: the printing example in the control app's Files list runs on a delta printer and lays plastic."""


def run(w) -> None:
    spool_id = next(e["id"] for e in w.catalogue if e.get("for_sale") and e["kind"] == "consumable" and {"spool:1.75", "material:petg"} <= set(e.get("compat", [])))
    nozzle_id = next(e["id"] for e in w.catalogue if e["name"] == "Brass nozzle 0.6 mm")
    wanted = ["printer_delta_r120", spool_id, nozzle_id]
    w.order(wanted)
    w.open_parcels()
    printer, spool, nozzle = (w.item(i) for i in wanted)
    w.put_on(spool, printer)
    w.put_on(nozzle, printer)
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the build plate", w.pieces)
    w.connect_control()
    w.page.click("[data-testid=add-sample-print-line\\.gcode]", timeout=120000)
    w.page.click("[data-testid=play-sample-print-line\\.gcode]", timeout=120000)
    w.wait("plastic on the plate", lambda: w.pieces()[0]["volume_mm3"] > 0, 1200)
    volume = w.steady("the print to finish", lambda: w.pieces()[0]["volume_mm3"])
    w.check(volume > 0.3, "the printing example deposits plastic", volume_mm3=volume)
