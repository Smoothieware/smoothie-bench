"""Golden scenario 29: with the spindle turning, taking the cutter out of the mill is refused with the reason."""


def run(w) -> None:
    wanted = ["mill_desktop_3axis", "endmill_3mm"]
    w.order(wanted)
    w.open_parcels()
    mill, tool = (w.item(i) for i in wanted)
    w.put_on(tool, mill)
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.connect_control()
    w.home()
    spindle = lambda: [p for p in w.get(f"/sessions/{w.session()}/state")["machine"]["peripherals"] if p["kind"] == "spindle"]
    w.send("M3 S50")
    w.wait("the loose collet warning", lambda: w.page.locator("[data-testid=control-loose]").count() == 1, 60)
    w.screenshot("loose")
    w.wait("the spindle to turn", lambda: any(p["is_on"] and p["value"] > 0 for p in spindle()), 600)
    w.close_computer()
    w.select(mill)
    w.page.click(f"[data-testid=takeoff-{tool}]")
    w.wait("the refusal", lambda: "WKS_SPINDLE_RUNNING" in w.page.inner_text("body"), 120)
    location = w.items()[tool]["location"]
    w.check("on_machine" in location, "the cutter stays in the machine", location=location)
    w.screenshot("refused")
    # Stopped, the nut can be tightened, and the cutter then stays quiet.
    w.connect_control()
    w.send("M5")
    w.wait("the spindle to stop", lambda: not any(p["is_on"] and p["value"] > 0 for p in spindle()), 600)
    w.close_computer()
    w.page.wait_for_timeout(20000)  # the spindle needs to spin down before the nut can be reached
    w.select(mill)
    w.rail_do(mill, "wrench", lambda: w.items()[tool]["state"]["tight"], "the cutter tightened", aim=tool)
