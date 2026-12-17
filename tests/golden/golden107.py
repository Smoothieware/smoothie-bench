"""Unpack, carry and retrieve by mouse alone. Then cycle, move, cancel and use history by keyboard."""
from golden101 import trip
from placement_adapter import capture_room


def run(w):
    page = w.page
    w.order(["caliper_150"])
    capture_room(page)
    parcel = w.sealed_parcels()[0]
    x, y, _ = w._canvas_xy(parcel)
    page.mouse.click(x, y)
    page.wait_for_function("() => !!testRoom.opening")
    page.wait_for_timeout(2000)
    # Project both ends of the physical tape. The gesture uses actual pointer events.
    ends = page.evaluate("""() => {
        const {parts, size_m:[,d,h]} = testRoom.opening;
        const rect = testRoom.canvas.getBoundingClientRect();
        return [0.46,-0.49].map(t => {
            const p = parts.parent.localToWorld(parts.position.clone().set(0,h/2,t*d)).project(testRoom.eye.camera);
            return [rect.x+(1+p.x)*rect.width/2, rect.y+(1-p.y)*rect.height/2];
        });
    }""")
    page.mouse.move(*ends[0])
    page.mouse.down()
    page.mouse.move(*ends[1], steps=26)
    page.mouse.up()
    w.wait("tape cut", lambda: not w.sealed_parcels(), 10)
    page.wait_for_timeout(2300)
    item = w.item("caliper_150")
    trip(w, item, mouse_only=True)
    page.wait_for_timeout(1000)
    page.focus("[data-testid=workshop-page]")
    for _ in range(6):
        page.keyboard.press("n")
        page.wait_for_timeout(450)
        panel = page.locator("[data-testid=workshop-item-panel]")
        if panel.count() and "caliper_150" in panel.inner_text():
            break
    else:
        raise AssertionError("caliper was not reachable by keyboard")
    location = lambda: w.items()[item]["location"]
    original = location()
    for finish in ("Escape", "Enter"):
        page.keyboard.press("m")
        page.keyboard.press("Shift+ArrowRight")
        w.wait("fine movement", lambda: location()["surface"]["x_mm"] == original["surface"]["x_mm"] + 1, 8)
        moved = location()
        page.keyboard.press(finish)
        if finish == "Escape":
            w.wait("cancelled keyboard nudge", lambda: location() == original, 8)
        page.wait_for_timeout(700)
    page.keyboard.press("Control+z")
    w.wait("undo keyboard move", lambda: location() == original, 8)
    page.wait_for_selector("[data-testid=workshop-redo]:enabled", state="attached")
    page.keyboard.press("Control+y")
    w.wait("redo keyboard move", lambda: location() == moved, 8)
    w.check(True, "one tool from sealed parcel through retrieval and keyboard history", item=item, moved=moved)
