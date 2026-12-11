"""Golden scenario 40: an IR thermometer reads a running printer's temperatures from the simulator."""


def run(w) -> None:
    printer = next(e["id"] for e in w.catalogue if (e.get("machine") or {}).get("template") == "corexy_printer_250" and e["for_sale"])
    meter = next(e["id"] for e in w.catalogue if e["name"] == "IR thermometer")
    w.order([printer, meter])
    w.open_parcels()
    machine = w.item(printer)
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the session", w.session)
    w.page.click("[data-testid=measure-temperature]", timeout=120_000)
    reading = w.page.locator("text=IR thermometer: hot end")
    reading.wait_for(timeout=60_000)
    text = reading.inner_text()
    state = w.get(f"/sessions/{w.session()}/state")["extruders"][0]
    w.screenshot("thermometer")
    w.check(f"{state['hotend_c']:.0f}"[:2] in text, "the reading matches the simulator", text=text, simulator=state["hotend_c"], bed=state["bed_c"])
