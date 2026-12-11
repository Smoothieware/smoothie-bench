"""Golden scenario 22: an example program is copied to the card and run by the firmware."""


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    machine = w.item("mill_desktop_3axis")
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.connect_control()
    w.home()
    w.send("G91")
    w.send("G0 X-40 Y-40 F3000")
    w.send("G90", 5000)
    w.page.click("[data-testid=add-sample-square-20mm\\.gcode]", timeout=120000)
    w.page.click("[data-testid=preview-sample-square-20mm\\.gcode]", timeout=120000)
    caption = w.page.inner_text("[data-testid=toolpath-caption]", timeout=120000)
    w.check("20" in caption, "the example is on the card and drawn", caption=caption)
    w.page.click("[data-testid=play-sample-square-20mm\\.gcode]", timeout=120000)
    w.wait("the console to report the played file",
           lambda: "sample-square" in w.page.inner_text("[data-testid=control-console]"), 180)
    w.page.wait_for_timeout(30000)
    console = w.page.inner_text("[data-testid=control-console]")
    w.check("error" not in console.lower(), "the firmware runs the example without an error", console=console[-600:])
    w.screenshot("sample-run")
    w.page.click("[data-testid=add-sample-circle-20mm\\.gcode]", timeout=120000)
    w.page.click("[data-testid=play-sample-circle-20mm\\.gcode]", timeout=120000)
    w.wait("the circle to be played",
           lambda: "Playing /sd/gcode/sample-circle" in w.page.inner_text("[data-testid=control-console]"), 180)
    w.page.wait_for_timeout(20000)
    console = w.page.inner_text("[data-testid=control-console]")
    w.check("error" not in console.lower(), "the firmware runs the circle without an error", console=console[-600:])
