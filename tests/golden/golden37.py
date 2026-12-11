"""Golden scenario 37: with the macro keys in the workshop, a numeric keypad key runs a control app macro."""


def run(w) -> None:
    keys = next(e["id"] for e in w.catalogue if e["name"] == "Numpad macro keys")
    w.check("macro" in keys, "the keypad's catalogue id", id=keys)
    wanted = ["mill_desktop_3axis", keys]
    w.order(wanted)
    w.open_parcels()
    mill = w.item("mill_desktop_3axis")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the session", w.session)
    w.connect_control()
    w.home()
    height = lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["tip_mm"][2]
    before = w.steady("the machine at rest", height)
    w.page.wait_for_selector("[data-testid=control-keypad]", timeout=60_000)
    w.page.click("[data-testid=control-keypad]")
    # The second example macro lifts 10 mm.
    w.page.keyboard.press("Numpad2")
    w.wait("the lift", lambda: abs(height() - before) > 9, 600)
    after = w.steady("the lift to finish", height)
    w.screenshot("keypad")
    w.check(abs(abs(after - before) - 10) < 0.1, "the keypad key ran the lift macro", before=before, after=after)
