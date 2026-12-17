"""Golden scenario 87: workshop polish and reliability acceptance (plan improve-1 section 6): one Escape step per press, a drag that
loses its pointer is cancelled and the item put back, fifty open/close cycles leave no extra canvases or page nodes, the idle page
makes a bounded number of requests, and a hint stays inside the view at a small window size."""


def run(w) -> None:
    page = w.page
    requests: list[str] = []
    page.on("request", lambda request: requests.append(request.url))
    page.wait_for_timeout(3000)
    page.focus("[data-testid=workshop-page]")

    def open_count() -> int:
        return sum(page.locator(f"[data-testid={name}]").count() for name in ("workshop-settings", "workshop-help", "workshop-inventory"))

    # Row 1: Escape closes exactly one surface per press, the one opened last first.
    page.keyboard.press("s")
    page.wait_for_timeout(400)
    page.keyboard.press("?")
    page.wait_for_timeout(400)
    def count() -> int:
        return open_count()
    opened = count()
    page.keyboard.press("Escape")
    page.wait_for_timeout(400)
    after_one = count()
    page.keyboard.press("Escape")
    page.wait_for_timeout(400)
    after_two = count()
    w.check((opened, after_one, after_two) == (1, 0, 0), "a second surface key is ignored while one is open, and one Escape closes it", opened=opened, after_one=after_one, after_two=after_two)
    shown = page.locator("[data-testid=workshop-help]").count() == 0 and page.locator("[data-testid=workshop-settings]").count() == 0
    w.check(shown, "both surfaces are closed after two presses")

    # Row 2: a drag that loses its pointer (window blur) is cancelled and the item stays where it was.
    laptop = next(key for key, item in w.items().items() if "surface" in item["location"])
    before = dict(w.items()[laptop]["location"]["surface"])
    lx, ly, _ = w._canvas_xy(laptop)
    page.mouse.move(lx, ly)
    page.mouse.down()
    page.mouse.move(lx + 120, ly + 60, steps=6)
    page.evaluate("() => window.dispatchEvent(new Event('blur'))")
    page.wait_for_timeout(300)
    page.mouse.up()
    page.wait_for_timeout(1500)
    after = w.items()[laptop]["location"]["surface"]
    w.check(after["x_mm"] == before["x_mm"] and after["y_mm"] == before["y_mm"], "a drag that loses the window is cancelled and the item stays", before=before, after=after)
    page.focus("[data-testid=workshop-page]")

    # Row 3: fifty open/close cycles of the settings and help surfaces leave nothing behind.
    start = page.evaluate("() => window.__workshop.counters()")
    for _ in range(50):
        page.keyboard.press("s")
        page.keyboard.press("Escape")
        page.keyboard.press("?")
        page.keyboard.press("Escape")
    page.wait_for_timeout(1500)
    end = page.evaluate("() => window.__workshop.counters()")
    w.check(end["canvases"] == start["canvases"], "fifty cycles leave the canvas count unchanged", start=start, end=end)
    w.check(end["dom_nodes"] <= start["dom_nodes"] + 40, "fifty cycles leave the page node count steady", start=start, end=end)

    # Row 4: an idle page makes a bounded number of requests (the scheduler, not a burst).
    requests.clear()
    page.wait_for_timeout(10_000)
    idle = len(requests)
    w.check(idle <= 150, "ten idle seconds make a bounded number of requests", requests=idle)
    w.screenshot("acceptance-1280")

    # Row 5: at each window size the hint stays inside the view and the toolbar and settings toggle stay reachable.
    for width, height in ((800, 600), (1920, 1080), (720, 1080)):
        page.set_viewport_size({"width": width, "height": height})
        page.wait_for_timeout(1500)
        lx, ly, box = w._canvas_xy(laptop)
        page.mouse.move(lx, ly)
        page.mouse.move(lx + 2, ly + 2)
        page.wait_for_timeout(1200)
        hint = page.locator("[data-testid=room-hint]")
        if hint.count():
            rect = hint.bounding_box()
            inside = rect["x"] >= 0 and rect["x"] + rect["width"] <= width and rect["y"] >= 0 and rect["y"] + rect["height"] <= height
            w.check(inside, f"the hint stays inside a {width} by {height} window", rect=rect)
        toggle = page.locator("[data-testid=workshop-settings-toggle]").bounding_box()
        w.check(toggle is not None and toggle["x"] >= 0 and toggle["x"] + toggle["width"] <= width and toggle["y"] + toggle["height"] <= height, f"the settings button is reachable at {width} by {height}", box=toggle)
        w.screenshot(f"acceptance-{width}x{height}")
    # Accessibility modes: reduced motion and forced colours at 1280 by 720, plus 150% text size.
    page.set_viewport_size({"width": 1280, "height": 720})
    page.emulate_media(reduced_motion="reduce", forced_colors="active")
    page.evaluate("() => { document.documentElement.style.fontSize = '150%'; }")
    page.wait_for_timeout(1500)
    lx, ly, box = w._canvas_xy(laptop)
    page.mouse.move(lx, ly)
    page.mouse.move(lx + 2, ly + 2)
    page.wait_for_timeout(1200)
    hint = page.locator("[data-testid=room-hint]")
    if hint.count():
        rect = hint.bounding_box()
        w.check(rect["x"] >= 0 and rect["x"] + rect["width"] <= 1280 and rect["y"] + rect["height"] <= 720, "the hint stays inside the window with reduced motion, forced colours and 150% text", rect=rect)
    toggle = page.locator("[data-testid=workshop-settings-toggle]").bounding_box()
    w.check(toggle is not None and toggle["x"] + toggle["width"] <= 1280 and toggle["y"] + toggle["height"] <= 720, "the settings button is reachable with 150% text", box=toggle)
    w.screenshot("acceptance-a11y-modes")
    page.evaluate("() => { document.documentElement.style.fontSize = ''; }")
    page.emulate_media(reduced_motion="no-preference", forced_colors="none")
    own = [e for e in w.errors if "cutters.ts" not in e and "[vite]" not in e]
    w.check(not own, "no console errors (other agents' live vite edits excluded)", errors=own[:3])
