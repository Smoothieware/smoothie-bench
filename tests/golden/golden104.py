"""A blank carried from the tray onto a turned desktop mill."""
import math
from uuid import uuid4


def run(w):
    page = w.page
    material = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    w.order(["mill_desktop_3axis", material])
    w.open_parcels()
    mill = w.item("mill_desktop_3axis")
    stock = w.item(material)
    location = w.items()[mill]["location"]
    location["surface"].update(yaw_deg=90, x_mm=1450, y_mm=525)
    response = page.request.post(w.api_url + "/workshops/default/commands", data={
        "command_id": str(uuid4()), "commands": [{"move_item": {"item_id": mill, "to": location}}]})
    assert response.ok, response.text()
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.camera")
    page.wait_for_timeout(1700)
    w.select(mill)
    page.click("[data-testid=item-machine-view]", timeout=10000)
    page.wait_for_function("() => window.__workshop.camera().ready", timeout=15000)
    page.wait_for_timeout(1400)
    page.mouse.move(640, 400)
    page.mouse.wheel(0, 360)
    page.wait_for_timeout(1200)
    w.screenshot("tray")
    read = lambda: page.evaluate("window.__workshop.placement().hand")
    eye = page.evaluate("window.__workshop.camera().eye")
    x, y, box = w._canvas_xy(stock)
    mx, my, _ = w._canvas_xy(mill)
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(mx, my + 50, steps=9)
    for dy in [50, 90, 130, 170, 10, -20]:
        page.mouse.move(mx + 18, my + dy)
        page.wait_for_timeout(160)
        hand = read()
        if hand and hand["bed"]:
            break
    w.check(hand and hand["bed"] and hand["machine"] == mill, "tray blank reaches bed", hand=hand, tray=[x,y], centre=[mx,my])
    page.mouse.move(x, y, steps=8)
    page.wait_for_timeout(220)
    tray = read()
    w.check(tray and tray["bed"] is None and not tray["guides"], "no bed latch follows the hand onto the tray", tray=tray)
    page.mouse.move(mx + 18, my + dy, steps=8)
    page.wait_for_timeout(220)
    w.check(read()["bed"] == hand["bed"], "returning from the tray restores the same bed projection")
    page.mouse.wheel(0, 40)
    page.keyboard.down("Shift")
    page.mouse.move(mx + 28, my + dy, steps=5)
    page.wait_for_timeout(350)
    fine = read()
    page.keyboard.up("Shift")
    w.check(fine["bed"] and read()["bed"] == fine["bed"], "releasing Shift keeps the offset", preview=fine)
    w.screenshot("bed")
    pose = lambda: page.evaluate("id => window.__workshop.node_pose('item:'+id,id)", stock)
    def corner():
        node = pose()
        x, _, z = node["position"]
        a = node["rotation"][1]
        return [1000*x + 50*(math.cos(a)+math.sin(a)), 1000*z + 50*(math.cos(a)-math.sin(a))]
    preview = corner()
    page.mouse.up()
    w.wait("mounted stock", lambda: "on_machine" in w.items()[stock]["location"], 15)
    page.wait_for_timeout(1300)
    placed = w.items()[stock]["state"]["table_placement"]
    saved = corner()
    w.check(abs(placed["shift_x_mm"] - fine["bed"]["x_mm"]) <= 0.1 and
            abs(placed["shift_y_mm"] - fine["bed"]["y_mm"]) <= 0.1 and
            math.dist(preview, saved) <= 0.1, "same corner on rotated bed after authoritative reload",
            preview=preview, saved=saved, placed=placed)
    w.check(math.dist(eye, page.evaluate("window.__workshop.camera().eye")) < 1e-6,
            "carrying did not orbit the camera")
    w.screenshot("mounted")

    # Inject a definition refresh and a view exit into otherwise real mounted-stock drags.
    # Obtain the current scene through its development sampler only for this disposable page.
    from placement_adapter import capture_room
    capture_room(page)
    writes = []
    page.on("request", lambda r: writes.append(r.url) if r.method == "POST" and r.url.endswith("/commands") else None)
    for reason in ("replace", "leave"):
        x, y, _ = w._canvas_xy(stock)
        page.mouse.move(x, y)
        page.mouse.down()
        page.mouse.move(x + 24, y + 15, steps=4)
        sample = page.evaluate("window.__workshop.placement()")
        assert sample["hand"] and sample["hand"]["bed"], sample
        pointer = sample["owner"]["pointer_id"]
        if reason == "replace":
            page.evaluate("id => testRoom.define_machine(id, testRoom.models.models.get(id).definition)", mill)
        else:
            page.evaluate("testRoom.leave_view()")
        page.mouse.up()
        page.wait_for_timeout(600)
        sample = page.evaluate("window.__workshop.placement()")
        captured = page.evaluate("id => testRoom.canvas.hasPointerCapture(id)", pointer)
        w.check(not captured and not writes and sample == dict(hand=None, owner=None, phase="idle", helpers=0),
                "interrupted bed drag releases controls", reason=reason, sample=sample, writes=writes)
