"""Golden scenario 53: a USB stick carries a program file from the computer to the machine's card."""


def run(w) -> None:
    stick_id = next(e["id"] for e in w.catalogue if e["name"] == "USB stick")
    w.order(["plotter_corexy_400", stick_id])
    w.open_parcels()
    machine = w.item("plotter_corexy_400")
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the plotter to run", lambda: w.session(), 600)
    w.page.wait_for_timeout(5000)
    w.select(w.item(stick_id))
    w.page.set_input_files("[data-testid=card-file]", files=[{"name": "from_stick.gcode", "mimeType": "text/plain", "buffer": b"G0 X1\n"}], timeout=120000)
    w.wait("the copy report", lambda: "Copied from_stick.gcode" in w.page.inner_text("[data-testid=card-note]"), 180)
    w.check(True, "the stick copies a file to the card")
    w.select(machine)
    w.connect_control()
    w.wait("the file in the list", lambda: "from_stick.gcode" in w.page.inner_text("body"), 180)
    w.check(True, "the control app lists the copied file")
