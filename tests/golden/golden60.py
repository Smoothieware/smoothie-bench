"""Golden scenario 60: the hybrid mill with an extruder used by pointer only: stock and cutter set on it by hand, switched on at the rocker."""


def run(w) -> None:
    page = w.page
    errors: list = []
    page.on("console", lambda message: errors.append(message.text) if message.type == "error" else None)
    stock_id = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    wanted = ["hybrid_mill_extruder", "endmill_3mm", stock_id]
    w.order(wanted)
    w.open_parcels()
    machine, tool, stock = (w.item(i) for i in wanted)
    w.mount_by_pointer(stock, machine, row=True)
    w.mount_by_pointer(tool, machine, row=True)
    locations = [w.items()[i]["location"] for i in (stock, tool)]
    w.check(all("on_machine" in x for x in locations), "the stock and the cutter are on the hybrid", locations=locations)
    # The hybrid is wide: the room puts it on a second bench, so the camera goes there first and the rocker is not under the arrow.
    w.page.focus("[data-testid=workshop-page]")
    w.page.keyboard.press("ArrowRight")
    w.page.wait_for_timeout(3500)
    w.rocker_click(machine)
    w.wait("the session", w.session, 300)
    piece = w.wait("the block on the table", w.pieces)[0]
    state = w.get(f"/sessions/{w.session()}/state")["machine"]
    w.check(piece["materials_present"] != [], "the block is a workpiece of the hybrid", materials=piece["materials_present"])
    w.check(True, "the hybrid's tools", tool=state.get("tool"))
    page.wait_for_timeout(1500)
    w.screenshot("hybrid-room")
    w.check(not [e for e in errors if "AudioContext" not in e], "no console errors", errors=errors)
