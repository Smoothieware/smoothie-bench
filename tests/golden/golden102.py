"""One hundred real pointer grabs with interruptions and a rejected group-free drop."""
def run(w):
    page = w.page
    # Disable decorative hover sway so the actual camera eye can be compared exactly.
    page.emulate_media(reduced_motion="reduce")
    page.reload()
    page.wait_for_function("() => !!window.__workshop")
    w.order(["caliper_150"])
    w.open_parcels()
    item = w.item("caliper_150")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(2000)
    original = w.items()[item]["location"]
    camera = page.evaluate("window.__workshop.camera().eye")
    writes = []
    page.on("request", lambda r: writes.append(r.url) if r.method == "POST" and r.url.endswith(("/commands", "/undo", "/redo")) else None)
    for index in range(100):
        x, y, _ = w._canvas_xy(item)
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x + 25, y + 32)
        sample = page.evaluate("window.__workshop.placement()")
        assert sample["hand"] and sample["helpers"] > 0, (index, sample)
        pointer = sample["owner"]["pointer_id"]
        case = index % 5
        if case == 0:
            page.keyboard.press("Escape")
        elif case == 1:
            page.evaluate("window.dispatchEvent(new Event('blur'))")
        elif case == 2:
            page.evaluate("pointerId => window.dispatchEvent(new PointerEvent('pointercancel', {pointerId}))", pointer)
        elif case == 3:
            page.evaluate("id => document.querySelector('[data-testid=workshop-canvas]').releasePointerCapture(id)", pointer)
            page.mouse.move(x + 30, y + 32)
        else:
            page.mouse.move(-5, 350)
        page.mouse.up()
        page.wait_for_timeout(210)
        result = page.evaluate("window.__workshop.placement()")
        assert result == dict(hand=None, owner=None, phase="idle", helpers=0), (index, result)
        assert not page.evaluate("id => document.querySelector('[data-testid=workshop-canvas]').hasPointerCapture(id)", pointer)
        assert not writes, (index, writes)
    page.mouse.move(600, 450)
    page.wait_for_timeout(600)
    final = page.evaluate("window.__workshop.camera().eye")
    w.check(w.items()[item]["location"] == original and camera == final,
            "100 cancelled grabs, no writes, helpers, capture or camera drift", item=item, writes=writes, start=camera, end=final)
