"""Golden scenario 5: a SCARA pick and place with a tray feeder, a nozzle and a board; place one part."""


def run(w) -> None:
    feeder = next(e["id"] for e in w.catalogue if e["name"] == "Tray feeder")
    nozzle = next(e["id"] for e in w.catalogue if e["name"] == "Nozzle 503")
    board = next(e["id"] for e in w.catalogue if e["name"] == "Bare board 100 x 80")
    wanted = ["pick_place_scara", feeder, nozzle, board]
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()
    machine, tray, tip_item, pcb = (w.item(i) for i in wanted)
    w.put_on(tray, machine)
    w.put_on(pcb, machine)
    w.put_on(tip_item, machine)
    mounted = [w.items()[i]["location"] for i in (tray, pcb, tip_item)]
    w.check(all("on_machine" in x for x in mounted), "the feeder, board and nozzle are on the machine", locations=mounted)
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    state = w.wait("the pick and place to run", lambda: w.session() and w.get(f"/sessions/{w.session()}/state"), 300)
    w.check(state["machine"]["parts"]["placed_total"] == 0 and not w.pieces(), "nothing placed yet and the board is no workpiece", parts=state["machine"]["parts"])
    lanes = {f["feeder_id"]: f["remaining"] for f in state["machine"]["parts"]["feeders"]}
    w.check(lanes.get("workshop_lane_0") == 20 and "tray" in lanes, "the mounted feeder is a feeder of the simulated machine", lanes=lanes)
    w.connect_control()
    tip = w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["tip_mm"]
    # To the tray's pick position (40, 30, -45), straight down, vacuum on, carry 20 mm along X, vacuum off.
    program = "\n".join([
        "G21", "G91", f"G0 X{40 - tip[0]:.3f} Y{30 - tip[1]:.3f}", f"G1 Z{-45 - tip[2]:.3f} F3000", "M400", "M10", "G4 P200",
        "G1 Z10 F3000", "G0 X20", "G1 Z-10 F3000", "M400", "M11", "G4 P200", "G1 Z10 F3000", "G90", "M400", "",
    ])
    w.run_program("place.gcode", program, 5)
    parts = w.wait("the part to be placed", lambda: (p := w.get(f"/sessions/{w.session()}/state")["machine"]["parts"])["placed_total"] >= 1 and p, 600)
    w.check(parts["placed_total"] == 1 and next(f["remaining"] for f in parts["feeders"] if f["feeder_id"] == "tray") == 19, "one part left the tray and was placed", parts=parts)
    w.screenshot("control")
    w.close_computer()
    w.select(machine)
    w.screenshot("pnp")
    codes = [x.get("code") for x in w.get(f"/sessions/{w.session()}/state").get("warnings", [])]
    w.check(True, "simulator warnings", codes=codes)
