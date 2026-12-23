"""Golden scenario 3: a laser, a honeycomb bed and a cardboard sheet; engrave one line, cut another."""

# The sheet is 3 mm thick and the lens focuses 20 mm below the head, so the head works at Z23.
ENGRAVE = "G21\nG90\nG0 Z23\nG0 X150 Y150 F6000\nG1 X190 Y150 S0.15 F3000\nG0 X150 Y150\nM400\n"
CUT = "G21\nG90\nG0 Z23\nG0 X150 Y200 F6000\n" + "G1 X190 Y200 S1 F120\nG1 X150 Y200 S1 F120\n" * 2 + "G0 X150 Y250\nM400\n"


def run(w) -> None:
    sheet_id = next(e["id"] for e in w.catalogue if e["name"] == "Cardboard sheet 300 x 300")
    bed_id = next(e["id"] for e in w.catalogue if e["name"] == "Honeycomb panel")
    wanted = ["laser_corexy_400", sheet_id, bed_id]
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()
    laser, sheet, bed = (w.item(i) for i in wanted)
    w.put_on(bed, laser)
    w.put_on(sheet, laser)
    w.select(laser)
    w.hold(laser, sheet, "resting")
    w.select(laser)
    w.page.wait_for_timeout(1500)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the sheet on the bed", w.pieces)[0]
    warning = w.items()[laser]["state"].get("warning") or ""
    w.check("WKS_NO_EXTRACTION" in warning, "the laser warns that no fume extractor is fitted", warning=warning)
    w.check(piece["materials_present"] == ["cardboard"], "the sheet is cardboard", materials=piece["materials_present"])
    w.connect_control()
    w.home()
    console = lambda: w.page.inner_text("[data-testid=control-console]")
    for percent in ("50", "100"):
        w.page.select_option("[data-testid=control-laser-scale]", percent)
        w.wait(f"the laser scale {percent} to be accepted",
               lambda p=percent: f"M221 S{p}" in console() and "error" not in console().split(f"M221 S{p}")[-1].lower(), 120)
    w.check(True, "the firmware accepts the laser power scale", console=console()[-200:])
    w.send("G0 Z23")
    w.send("G0 X100 Y100 F6000", 5000)
    w.page.click("[data-testid=add-sample-engrave-20mm\\.gcode]", timeout=120000)
    w.page.click("[data-testid=play-sample-engrave-20mm\\.gcode]", timeout=120000)
    w.wait("the example engraving to mark the sheet", lambda: w.dose_peak(piece["id"]) > 0, 600)
    w.steady("the example to finish", lambda: w.dose_peak(piece["id"]))
    w.check(w.pieces()[0]["removed_mm3"] < 0.5, "the engraving example marks without cutting")
    w.run_program("engrave.gcode", ENGRAVE, 5)
    w.wait("the engraving to start", lambda: w.dose_peak(piece["id"]) > 0, 600)
    peak = w.steady("the engraving to finish", lambda: w.dose_peak(piece["id"]))
    engraved = w.pieces()[0]["removed_mm3"]
    w.check(peak > 0 and engraved < 0.5, "the engraving marked without cutting", peak_j_mm2=peak, removed_mm3=engraved)
    # The focus gauge: the engraving program leaves the head at its working height over the sheet.
    w.close_computer()
    w.select(laser)
    # The three stock inspection tools follow the height gauge on the rail.
    w.instrument(laser, 4)
    w.wait("the focus reading", lambda: "In focus" in w.page.inner_text("body"), 120)
    w.check(True, "the focus check reports the laser in focus")
    w.connect_control()
    w.run_program("cut.gcode", CUT, 5)
    w.wait("the cut to start", lambda: w.pieces()[0]["removed_mm3"] > engraved + 0.5, 900)
    removed = w.steady("the cut to finish", lambda: w.pieces()[0]["removed_mm3"], quiet_s=30)
    # A 40 mm slot, one or two 0.1 mm rays wide, through 3 mm: 12 to 24 mm3, seen at the default optimized resolution.
    w.check(8 < removed < 40, "the slow full-power passes cut through the sheet", removed_mm3=removed, peak_j_mm2=w.dose_peak(piece["id"]))
    reading = w.pieces()[0]
    w.check(not reading["milling_removed_mm3"] and reading["milling_tip_part_mm"] is None,
            "laser removal offers no milling chip source", removed_mm3=reading["removed_mm3"])
    codes = [warning.get("code") for warning in w.get(f"/sessions/{w.session()}/state").get("warnings", [])]
    w.screenshot("control")
    w.close_computer()
    w.select(laser)
    w.screenshot("laser")
    w.check("WKS_PART_NOT_HELD" not in codes, "a laser does not push on a loose sheet, so no hold warning", codes=codes)
