"""Golden scenario 89: workshop polish at a fractional device pixel ratio (1.25): the hint stays inside the window, the settings button is
reachable, one Escape closes the settings panel, and a drag that loses the window is cancelled."""

DEVICE_SCALE = 1.25


def run(w) -> None:
    page = w.page
    page.wait_for_timeout(3000)
    page.focus("[data-testid=workshop-page]")
    ratio = page.evaluate("() => window.devicePixelRatio")
    w.check(abs(ratio - 1.25) < 1e-6, "the page runs at a device pixel ratio of 1.25", ratio=ratio)
    laptop = next(i["item_id"] for i in w.items().values() if i["catalogue_id"] == "laptop")
    lx, ly, box = w._canvas_xy(laptop)
    page.mouse.move(lx, ly)
    page.mouse.move(lx + 2, ly + 2)
    page.wait_for_timeout(1200)
    hint = page.locator("[data-testid=room-hint]")
    if hint.count():
        rect = hint.bounding_box()
        w.check(rect["x"] >= 0 and rect["x"] + rect["width"] <= 1280 and rect["y"] + rect["height"] <= 800, "the hint stays inside the window at ratio 1.25", rect=rect)
    toggle = page.locator("[data-testid=workshop-settings-toggle]").bounding_box()
    w.check(toggle is not None and toggle["x"] + toggle["width"] <= 1280 and toggle["y"] + toggle["height"] <= 800, "the settings button is reachable at ratio 1.25", box=toggle)
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("s")
    page.wait_for_timeout(500)
    opened = page.locator("[data-testid=workshop-settings]").count()
    page.keyboard.press("Escape")
    page.wait_for_timeout(500)
    closed = page.locator("[data-testid=workshop-settings]").count()
    w.check((opened, closed) == (1, 0), "one Escape closes the settings panel at ratio 1.25", opened=opened, closed=closed)
    before = w.items()[laptop]["location"]
    page.mouse.move(lx, ly)
    page.mouse.down()
    page.mouse.move(lx + 60, ly + 40, steps=6)
    page.evaluate("() => window.dispatchEvent(new Event('blur'))")
    page.mouse.up()
    page.wait_for_timeout(1200)
    w.check(w.items()[laptop]["location"] == before, "a drag that loses the window stays put at ratio 1.25", before=before)
    w.screenshot("ratio-1-25")
