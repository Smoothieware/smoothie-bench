"""Golden scenario 26: the control app's touch plate routine finds the top of real stock and zeroes Z on it."""
import urllib.request


def run(w) -> None:
    stock_id = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    wanted = ["mill_desktop_3axis", stock_id, "endmill_3mm", "caliper_150"]
    w.order(wanted)
    w.open_parcels()
    mill, stock, tool, _calipers = (w.item(i) for i in wanted)
    w.put_on(stock, mill)
    w.put_on(tool, mill)
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    piece = w.wait("the workpiece", w.pieces)[0]
    w.connect_control()
    w.home()
    state = lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]
    tip = w.steady("the machine at rest", lambda: state()["tip_mm"])
    # On this mill machine X is part x and machine Y is minus part y; aim at the middle of the 100 mm block.
    origin = piece["origin_in_machine_mm"]
    dx, dy = origin[0] + 50 - tip[0], -(origin[1] + 50) - tip[1]
    w.check(True, "where things are", tool=state(), origin=origin)
    w.send("G91")
    w.send(f"G0 X{dx:.3f} Y{dy:.3f} F3000", 8000)
    w.send("G90")
    above = w.steady("the move over the block", lambda: state()["tip_mm"])
    w.page.click("summary:has-text('Probe routines')")
    w.page.fill("[data-testid=probe-travel]", "150")
    w.page.fill("[data-testid=probe-offset]", "1")
    w.page.fill("[data-testid=probe-retract]", "5")
    w.page.click("[data-testid=probe-z]")
    # The 1 mm ball touches 1 mm early, so zero is set at Z1 and the 5 mm retract leaves the work Z reading 6.
    w.wait("the probe to touch and retract", lambda: "Z 6.000" in w.page.inner_text("[data-testid=status-work]"), 2400)
    after = w.steady("the retract", lambda: state()["tip_mm"])
    console = w.page.inner_text("[data-testid=control-console]")
    w.check(after[2] < above[2] and "error" not in console.lower(), "the routine touched the stock and set Z zero", above=above, after=after, console=console[-500:])
    bounds = w.get(f"/sessions/{w.session()}/workpieces/{piece['id']}/material_bounds")
    part = state()["tip_part_mm"]
    contact = part[2] - 5 - 1  # retract, then the ball radius
    top = w.pieces()[0]["origin_in_machine_mm"][2] + bounds["max_mm"][2]
    w.check(True, "probe records", records=w.get(f"/sessions/{w.session()}/probe_results"))
    w.check(abs(contact - top) < 0.1, "contact is at the top of the simulated block", contact=contact, top=top, tip_part=part, bounds=bounds, origin=w.pieces()[0]["origin_in_machine_mm"])
    # Corner: lift is not needed to travel, the tool is above the block. Go outside the near corner, then below the top.
    def goto_part(x, y, z):
        now = state()["tip_part_mm"]
        for line in ("G91", f"G0 X{x - now[0]:.3f} Y{-(y - now[1]):.3f} F3000" if z is None else f"G1 Z{z - now[2]:.3f} F1000"):
            w.send(line)
        w.send("G90")
        w.steady("the positioning move", lambda: state()["tip_part_mm"])

    now_origin = w.pieces()[0]["origin_in_machine_mm"]
    face_x, face_y = now_origin[0], now_origin[1] + 100  # the near machine-Y face is the far part-y face
    goto_part(face_x - 5, face_y + 5, None)
    goto_part(face_x - 5, face_y + 5, 15)
    w.page.click("[data-testid=probe-corner]")
    w.wait("the corner routine to finish", lambda: w.page.inner_text("[data-testid=control-console]").count("[PRB:") >= 3, 2400)
    end = w.steady("the last retract", lambda: state()["tip_part_mm"])
    w.check(True, "corner records", records=w.get(f"/sessions/{w.session()}/probe_results"))
    console = w.page.inner_text("[data-testid=control-console]")
    # It ends 10 mm inside the X face and one ball radius plus the 5 mm retract outside the Y face.
    w.check("error" not in console.lower() and abs(end[0] - face_x - 10) < 0.1 and abs(end[1] - face_y - 6) < 0.1,
            "the corner routine touches both faces", end=end, faces=[face_x, face_y], console=console[-600:])
    w.screenshot("probed")
    # The milling example, from the top of the block, 40 mm in from the corner.
    goto_part(face_x + 5, face_y + 6, 30)
    goto_part(face_x + 30, face_y - 40, None)
    goto_part(face_x + 30, face_y - 40, 20)
    before_cut = w.pieces()[0]["removed_mm3"]
    w.check(True, "ready to cut", tip=state()["tip_part_mm"], removed=before_cut)
    w.page.click("[data-testid=add-sample-groove-20mm\\.gcode]", timeout=120000)
    w.page.click("[data-testid=play-sample-groove-20mm\\.gcode]", timeout=120000)
    w.wait("the example to cut", lambda: w.pieces()[0]["removed_mm3"] > before_cut + 1, 1500)
    w.check(True, "cutting", tip=state()["tip_part_mm"])
    w.wait("the example to cut enough", lambda: w.pieces()[0]["removed_mm3"] > before_cut + 90, 1500)
    cut = w.steady("the example cut to finish", lambda: w.pieces()[0]["removed_mm3"], quiet_s=30) - before_cut
    # A 3 mm cutter round a 20 mm square, 0.5 mm deep: about 120 mm3.
    w.check(90 < cut < 160, "the milling example cuts a shallow square", removed_mm3=cut)
    # The drilling grid and the pocket, each from the top of untouched stock.
    for name, x, y, low, high in (("sample-drill-grid", 60, -40, 100, 160), ("sample-pocket-12mm", 30, -80, 75, 130)):
        goto_part(face_x + 5, face_y + 6, 30)
        goto_part(face_x + x, face_y + y, None)
        goto_part(face_x + x, face_y + y, 20)
        before_cut = w.pieces()[0]["removed_mm3"]
        selector = name + "\\.gcode"
        w.page.click(f"[data-testid=add-{selector}]", timeout=120000)
        w.page.click(f"[data-testid=play-{selector}]", timeout=120000)
        w.wait(f"{name} to cut", lambda: w.pieces()[0]["removed_mm3"] > before_cut + 1, 1500)
        # A slow simulation can pause longer than the quiet time between two holes: wait for the least expected first.
        w.wait(f"{name} to cut enough", lambda: w.pieces()[0]["removed_mm3"] > before_cut + low, 1500)
        cut = w.steady(f"{name} to finish", lambda: w.pieces()[0]["removed_mm3"], quiet_s=40) - before_cut
        w.check(low < cut < high, f"{name} removes the expected material", removed_mm3=cut)
    w.close_computer()
    w.select(mill)
    with w.page.expect_download(timeout=300000) as saved:
        w.page.click("[data-testid=save-shape]")
    # The packaged headless Chromium hands downloads over as empty files, so read the same address directly.
    with urllib.request.urlopen(saved.value.url) as answer:
        shape = answer.read()
    # A binary STL is an 80 byte header, a count, then 50 bytes a triangle.
    triangles = int.from_bytes(shape[80:84], "little")
    w.check(saved.value.suggested_filename.endswith(".stl") and triangles > 100 and len(shape) == 84 + 50 * triangles and len(shape) < 60_000_000,
            "the milled block downloads as an STL", bytes=len(shape), triangles=triangles)
    w.close_computer()
    w.select(mill)
    w.instrument(mill, 1)
    w.wait("the caliper reading", lambda: "100.00 x 100.00 x 20.00 mm" in w.page.inner_text("[data-testid=height-reading]"), 120)
    w.check(True, "calipers read the block's size", reading=w.page.inner_text("[data-testid=height-reading]"))
    w.screenshot("calipers")
    # Cutter wear is counted by the simulator and shown in the machine view.
    w.page.click("[data-testid=item-simulation]")
    w.wait("the wear panel", lambda: w.page.locator("[data-testid=consumables-panel]").count() == 1, 600)
    wear = w.page.inner_text("[data-testid=consumables-panel]")
    w.check("mm" in wear and any(ch.isdigit() for ch in wear), "the machine view shows the cutter's wear", wear=wear)
    w.screenshot("wear")
