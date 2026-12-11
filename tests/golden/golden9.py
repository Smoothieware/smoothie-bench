"""Golden scenario 9: every machine the shop sells as simulated that no other scenario runs is unpacked,
switched on and homed with the real firmware."""

MACHINES = ["mill_5axis_trunnion", "mill_5axis_head", "router_1300", "hybrid_mill_extruder", "delta_spindle"]


def run(w) -> None:
    ids = [next(e["id"] for e in w.catalogue if e["id"].startswith(family) and e["for_sale"]) for family in MACHINES]
    for _ in range(4):
        w.page.click("[data-testid=workshop-add-right]")
        w.page.wait_for_timeout(1500)
    w.order(ids + ["caliper_150"])
    w.open_parcels()
    laptop = w.item("laptop")
    caliper = w.item("caliper_150")
    # The button acts on the bench in view, so walk to the one the caliper was unpacked on.
    for _ in range(6):
        if w.page.locator("[data-testid=workshop-put-away]").count():
            break
        w.page.click("[data-testid=workshop-next]")
        w.page.wait_for_timeout(1500)
    w.page.click("[data-testid=workshop-put-away]")

    def stored():
        location = w.items()[caliper]["location"]
        return isinstance(location, dict) and ("wall" in location or "drawer" in location)

    w.wait("the caliper to be put away", stored, 120)
    w.check(stored(), "loose tools are put away from the bench", location=w.items()[caliper]["location"])
    w.screenshot("put-away")
    failures = []
    for catalogue_id in ids:
        machine = w.item(catalogue_id)
        heard = len(w.errors)
        try:
            w.select(machine)
            w.page.click("[data-testid=item-power]")
            w.wait(f"{catalogue_id} to run", lambda: w.items()[machine]["state"]["powered"] and w.session()
                   and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
            w.page.wait_for_timeout(8000)
            w.select(laptop)
            w.page.select_option("[data-testid=item-link]", machine)
            w.connect_control()
            w.home()
            state = w.get(f"/sessions/{w.session()}/state")
            codes = sorted({warning.get("code") for warning in state.get("warnings", [])})
            halted = w.page.inner_text("[data-testid=control-state]")
            w.screenshot(catalogue_id)
            w.check(True, "ran", machine=catalogue_id, tip=state["machine"]["tool"]["tip_mm"], warnings=codes, control=halted,
                    errors=w.errors[heard:])
            w.close_computer()
            w.select(machine)
            w.page.click("[data-testid=item-power]")
            w.wait(f"{catalogue_id} to stop", lambda: not w.items()[machine]["state"]["powered"] and not w.session(), 600)
        except Exception as error:
            w.screenshot(f"failed-{catalogue_id}")
            failures.append((catalogue_id, str(error)[:300]))
            break
    w.check(not failures, "every simulated machine powers on and homes", failures=failures)
