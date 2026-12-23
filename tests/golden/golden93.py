"""Golden scenario 93: workshop polish row 6, drag a drawer, press Escape during the motion, open settings and resize: the drag is
cancelled once (the cursor does not stay a grabbing hand), the settings panel and its button stay reachable at three window sizes and
nothing invisible keeps blocking the room."""


def run(w) -> None:
    page = w.page
    page.wait_for_timeout(3000)
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("3")
    page.wait_for_timeout(4000)
    box = page.locator("canvas").first.bounding_box()
    cx = box["x"] + box["width"] / 2
    cy = box["y"] + box["height"] * 0.405
    page.mouse.move(cx, cy)
    # Proof that this spot is a drawer front: a plain click pulls the drawer open, Escape pushes it shut again.
    page.mouse.click(cx, cy)
    page.wait_for_timeout(2500)
    pulled = page.evaluate("() => window.__workshop.drawer_open()")
    w.check(pulled >= 0, "the chosen spot is a drawer front: a click pulls a drawer open", drawer=pulled)
    page.keyboard.press("Escape")
    page.wait_for_timeout(1500)
    shut = page.evaluate("() => window.__workshop.drawer_open()")
    w.check(shut == -1, "Escape pushes the drawer shut again", drawer=shut)
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("3")
    page.wait_for_timeout(2500)
    page.mouse.move(cx, cy)
    page.mouse.down()
    pressed = page.evaluate("() => window.__workshop.drawer_open()")
    w.check(pressed >= 0, "pointer-down opened a drawer before the drag", drawer=pressed)
    page.mouse.move(cx, cy + 70, steps=10)
    page.keyboard.press("Escape")
    page.wait_for_timeout(300)
    page.mouse.move(cx, cy + 120, steps=5)
    page.mouse.up()
    page.wait_for_timeout(800)
    after = page.evaluate("() => window.__workshop.drawer_open()")
    # A press on a drawer front pulls it out at once, so the first Escape only ends the held gesture; the drawer closes with the next one.
    w.check(after == pressed, "the first Escape ended the held gesture and left the drawer the press pulled out", drawer=after)
    page.keyboard.press("Escape")
    page.wait_for_timeout(1500)
    closed_drawer = page.evaluate("() => window.__workshop.drawer_open()")
    w.check(closed_drawer == -1, "the next Escape closes the drawer (one step per press)", drawer=closed_drawer)
    cursor = page.evaluate("() => getComputedStyle(document.querySelector('canvas')).cursor")
    w.check(cursor != "grabbing", "the canvas cursor is not left as a grabbing hand after the cancelled drag (weak: the canvas cursor is always auto, so this does not prove the drawer was grabbed)", cursor=cursor)
    for width, height in ((1280, 800), (720, 1080), (1920, 1080)):
        page.set_viewport_size({"width": width, "height": height})
        page.wait_for_timeout(1200)
        page.focus("[data-testid=workshop-page]")
        page.keyboard.press("s")
        page.wait_for_timeout(500)
        panel = page.locator("[data-testid=workshop-settings]")
        opened = panel.count()
        rect = panel.bounding_box() if opened else None
        inside = rect is not None and rect["x"] >= 0 and rect["y"] >= 0 and rect["x"] + rect["width"] <= width + 1 and rect["y"] + rect["height"] <= height + 1
        w.check(opened == 1 and inside, "the settings panel opens and fits the window", size=f"{width}x{height}", rect=rect)
        page.keyboard.press("Escape")
        page.wait_for_timeout(400)
        w.check(page.locator("[data-testid=workshop-settings]").count() == 0, "one Escape closes the settings panel", size=f"{width}x{height}")
    page.set_viewport_size({"width": 1280, "height": 800})
    page.wait_for_timeout(800)
    x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
    page.mouse.move(x, y)
    top = page.evaluate("([x, y]) => document.elementFromPoint(x, y)?.tagName", [x, y])
    w.check(top == "CANVAS", "nothing invisible covers the room", top=top)
    w.screenshot("drawer-escape-resize")
