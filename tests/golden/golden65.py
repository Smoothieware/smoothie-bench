"""Golden scenario 65: named machines of real makes (prusa_mk4s, prusa_core_one, ultimaker_s5, glowforge_pro, epilog_zing_24, universal_vls660, trotec_speedy_400) are ordered, unpacked, switched on and homed with the real firmware."""

MACHINES = ["prusa_mk4s", "prusa_core_one", "ultimaker_s5", "glowforge_pro", "epilog_zing_24", "universal_vls660", "trotec_speedy_400", "signstech_1060"]


def run(w) -> None:
    ids = [next(e["id"] for e in w.catalogue if e["id"].startswith(family) and e["for_sale"]) for family in MACHINES]
    for _ in range(4):
        w.page.click("[data-testid=workshop-add-right]")
        w.page.wait_for_timeout(1500)
    import json, urllib.request, uuid
    lines = [{"catalogue_id": wanted, "quantity": 1} for wanted in ids + ["caliper_150"]]
    # The order goes through the API: the shop window's basket buttons are covered by golden18.
    request = urllib.request.Request(
        w.api_url + "/workshops/default/commands",
        data=json.dumps({"command_id": str(uuid.uuid4()), "commands": [{"place_order": {"lines": lines, "slot_id": None}}]}).encode(),
        headers={"Content-Type": "application/json"}, method="POST")
    urllib.request.urlopen(request).read()
    w.wait("the parcels to arrive", lambda: len(w.items()) > 1)
    w.page.wait_for_timeout(1500)
    w.open_parcels()
    laptop = w.item("laptop")
    caliper = w.item("caliper_150")
    # The button acts on the bench in view, so walk to the one the caliper was unpacked on.
    for _ in range(6):
        if w.page.locator("[data-testid=workshop-put-away]").count():
            continue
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
                   and w.get(f"/sessions/{w.session()}")["state"] == "running", 1500)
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
            import json as _json
            try:
                boards = w.get("/boards")
            except Exception as problem:
                boards = str(problem)
            print(_json.dumps({"debug": catalogue_id, "console": w.errors[heard:][-6:], "boards": boards, "item": w.items()[machine]["state"]}, default=str)[:3000], flush=True)
            w.screenshot(f"failed-{catalogue_id}")
            failures.append((catalogue_id, str(error)[:300]))
            continue
    w.check(not failures, "every simulated machine powers on and homes", failures=failures)
