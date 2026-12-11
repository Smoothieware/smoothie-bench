"""Golden scenario 49: the pick-and-place example in the control app's Files list plays on a SCARA pick and place without an alarm and reports how many parts it placed."""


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
    w.page.click("[data-testid=add-sample-pick-and-place\\.gcode]", timeout=120000)
    w.page.click("[data-testid=play-sample-pick-and-place\\.gcode]", timeout=120000)
    w.page.wait_for_timeout(15000)
    state = w.get(f"/sessions/{w.session()}/state")
    machine_state = state["machine"].get("state") or state.get("state")
    placed = state["machine"]["parts"]["placed_total"]
    w.check(str(machine_state).lower() not in ("alarm",), "the pick-and-place example plays without an alarm", state=machine_state, placed_total=placed)
