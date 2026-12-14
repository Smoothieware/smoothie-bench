"""Golden scenario 45: three calipers are moved into a drawer with the keyboard and the tidy button packs them without overlap."""


def run(w) -> None:
    w.order(["caliper_150", "caliper_150", "caliper_150"])
    w.open_parcels()
    page = w.page
    calipers = [i for i, v in w.items().items() if v["catalogue_id"] == "caliper_150"]
    w.check(len(calipers) == 3, "three calipers arrived", count=len(calipers))
    for caliper in calipers:
        w.select(caliper)
        page.keyboard.press("m")
        page.keyboard.press("PageDown")
        page.wait_for_timeout(800)
        page.keyboard.press("Enter")
        w.wait("the caliper to be in a drawer", lambda c=caliper: "drawer" in w.items()[c]["location"], 60)
    page.keyboard.press("Escape")
    page.keyboard.press("3")
    # Drawers start shut and a thing put into one pulls it out; the button shuts a drawer that is out, so press it only when shut.
    if page.get_attribute("[data-testid=workshop-drawer-1]", "aria-pressed") != "true":
        page.click("[data-testid=workshop-drawer-1]")
    page.wait_for_timeout(1500)
    w.screenshot("before-tidy")
    page.click("[data-testid=workshop-tidy-drawer]")
    page.wait_for_timeout(2500)
    w.screenshot("after-tidy")
    spots = [w.items()[c]["location"]["drawer"] for c in calipers]
    boxes = [(s["x_mm"], s["y_mm"]) for s in spots]
    w.check(len(set(boxes)) == 3, "the three calipers lie on three different spots", spots=spots)
