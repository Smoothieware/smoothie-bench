"""Golden scenario 58: a pen plotter used by pointer only: unpack, drag the paper and the marker on, switch on at the rocker, draw two lines."""
import math

DRAW = "G21\nG90\nG0 Z15\nG0 X150 Y150 F6000\nG1 Z5 F600\nG1 X200 Y150 F3000\nG1 X200 Y180\nG0 Z15\nG0 X100 Y100\nM400\n"


def run(w) -> None:
    page = w.page
    errors: list = []
    page.on("console", lambda message: errors.append(message.text) if message.type == "error" else None)
    paper = next(e["id"] for e in w.catalogue if e["name"] == "Paper A4 pad")
    pen = next(e["id"] for e in w.catalogue if e["name"] == "Felt marker")
    w.order(["plotter_corexy_400", paper, pen])
    w.open_parcels()
    plotter, sheet, marker = (w.item(i) for i in ["plotter_corexy_400", paper, pen])
    page.keyboard.press("Escape")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(3000)
    corner = page.locator("canvas").first.bounding_box()

    def item_at(item_id):
        spot = page.evaluate("id => window.__workshop.screen_position(id)", item_id)
        return corner["x"] + spot["x"], corner["y"] + spot["y"]

    def drag(item_id, target_id, dx=0, dy=0, wait_s=180):
        page.mouse.move(*item_at(item_id))
        page.mouse.down()
        x, y = item_at(target_id)
        page.mouse.move(x + dx, y + dy, steps=12)
        page.wait_for_timeout(1200)
        page.mouse.up()
        page.wait_for_timeout(1500)
        return "on_machine" in w.items()[item_id]["location"]

    def drag_on(item_id, target_id, offsets):
        for dx, dy in offsets:
            if drag(item_id, target_id, dx, dy):
                return
            page.wait_for_timeout(1500)
        w.wait(f"{item_id} on the machine", lambda: "on_machine" in w.items()[item_id]["location"], 20)

    drag_on(sheet, plotter, [(0, 0)])
    # Fitting the pad may move the camera; go back to the bench view so the marker is on screen.
    # The marker hangs on the pegboard after unpacking: step back to the whole bench so it is on screen.
    page.keyboard.press("Escape")
    page.wait_for_timeout(6000)
    corner = page.locator("canvas").first.bounding_box()
    w.screenshot("before-marker")
    # The marker hangs on the pegboard: look at the wall, carry it to the bottom edge until the view comes down to the
    # bench, then set it on the plotter.
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("2")
    page.wait_for_timeout(4000)
    corner = page.locator("canvas").first.bounding_box()
    page.mouse.move(*item_at(marker))
    page.mouse.down()
    page.mouse.move(corner["x"] + 640, corner["y"] + corner["height"] - 12, steps=14)
    page.wait_for_timeout(4000)
    corner = page.locator("canvas").first.bounding_box()
    x, y = item_at(plotter)
    page.mouse.move(x, y, steps=10)
    page.wait_for_timeout(1200)
    page.mouse.up()
    page.wait_for_timeout(1500)
    w.check(True, "marker after the carry", location=w.items()[marker]["location"])
    if "on_machine" not in w.items()[marker]["location"]:
        drag_on(marker, plotter, [(0, 0), (60, 100), (0, 60), (-40, 20), (40, -60)])
    spot = page.evaluate("([n, o]) => window.__workshop.where(n, o)", ["power", plotter])
    w.check(spot is not None, "the plotter's power rocker can be found on screen")
    page.mouse.click(corner["x"] + spot["x"], corner["y"] + spot["y"])
    piece = w.wait("the paper on the table", w.pieces)[0]
    w.check(piece["materials_present"] == ["paper"], "the pad is paper", materials=piece["materials_present"])
    w.wait("the marker in the holder", lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["active_tool"] == "marker_felt_2")
    w.connect_control()
    w.home()
    w.run_program("draw.gcode", DRAW, 5)
    page.wait_for_timeout(20000)
    w.steady("the drawing to finish", lambda: page.inner_text("[data-testid=control-position]"), quiet_s=40, timeout_s=900)
    layer = w.get(f"/sessions/{w.session()}/workpieces/{piece['id']}/layers/plotter?sheet=0")
    strokes = layer["strokes"]
    length = sum(math.dist(a, b) for s in strokes for a, b in zip(s["points"], s["points"][1:]))
    w.check(bool(strokes) and all(s["color"] == [25, 25, 25] for s in strokes), "the strokes are in the marker's ink", strokes=len(strokes))
    w.check(75 < length < 85, "only the two lines were drawn", length_mm=length)
    w.close_computer()
    page.wait_for_timeout(1500)
    w.screenshot("room-after-drawing")
    w.check(not [e for e in errors if "AudioContext" not in e], "no console errors", errors=errors)
