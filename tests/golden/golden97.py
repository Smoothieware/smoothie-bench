"""Workshop camera acceptance, with actual board motion and continuous Chromium frame capture."""
import base64
import json
import math
import urllib.error
import urllib.request
import uuid

from golden6 import ask
from websockets.sync.client import connect


def capture(w):
    """Keep timed frames under the scenario output directory, including interrupted glides."""
    channel = w.page.context.new_cdp_session(w.page)
    folder = w.folder / "flight"
    folder.mkdir()
    times = []

    def frame(event):
        path = folder / f"{len(times):05}.jpg"
        path.write_bytes(base64.b64decode(event["data"]))
        times.append(event["metadata"]["timestamp"])
        channel.send("Page.screencastFrameAck", {"sessionId": event["sessionId"]})

    channel.on("Page.screencastFrame", frame)
    channel.send("Page.startScreencast", {"format": "jpeg", "quality": 85, "everyNthFrame": 1})

    def finish():
        channel.send("Page.stopScreencast")
        channel.detach()
        (folder / "times.json").write_text(json.dumps(times))
        w.check(len(times) > 10, "continuous camera frames", count=len(times), folder=str(folder))

    return finish


def run(w):
    page = w.page
    failures = []
    def response(r):
        if r.status >= 400:
            failure = [r.status, r.url, r.request.post_data]
            failures.append(failure)
            print(json.dumps({"type": "warning", "response": failure}), flush=True)

    page.on("response", response)
    page.on("requestfailed", lambda r: failures.append([r.failure, r.url]) if r.failure != "net::ERR_ABORTED" else None)
    page.wait_for_function("() => !!window.__workshop?.camera")
    camera = lambda: page.evaluate("() => window.__workshop.camera()")
    renderer = camera()["gpu"]
    w.check(renderer and not any(s in renderer.lower() for s in ("swiftshader", "llvmpipe", "software")), "GPU-backed workshop", renderer=renderer)
    ids = [next(e["id"] for e in w.catalogue if e["id"].startswith(name) and e["for_sale"])
           for name in ("mill_desktop_3axis", "mill_5axis_trunnion")]
    for _ in range(2):
        page.click("[data-testid=workshop-add-right]")
        page.wait_for_timeout(800)
    pendant_id = next(e["id"] for e in w.catalogue if e["kind"] == "pendant" and e["for_sale"])
    lines = [{"catalogue_id": name, "quantity": 1} for name in ids + ["endmill_3mm", pendant_id]]
    def post(path, body):
        request = urllib.request.Request(w.api_url + path, data=json.dumps(body).encode(),
            headers={"Content-Type": "application/json"}, method="POST")
        try:
            with urllib.request.urlopen(request) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            raise AssertionError((path, body, error.code, error.read().decode())) from error

    def commands(*actions):
        return post("/workshops/default/commands", {"command_id": str(uuid.uuid4()), "commands": actions})

    commands({"place_order": {"lines": lines, "slot_id": None}})
    w.wait("parcels", w.sealed_parcels)
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.camera")
    page.wait_for_timeout(2500)
    w.open_parcels()
    mill, other = (w.item(name) for name in ids)
    # Reserve an empty end bench for the asymmetric mill. Random unpack order otherwise
    # sometimes leaves the pendant in the footprint swept out by the rotated mill.
    commands({"add_slot": {"side": "right", "spec": None}})
    bench = w.get("/workshops/default")["slots"][-1]["slot_id"]
    location = {"surface": {"slot": bench, "x_mm": 1100, "y_mm": 375, "yaw_deg": 0, "stacked_on": None}}
    commands({"move_item": {"item_id": mill, "to": location}})
    pendant = w.item(pendant_id)
    commands({"link_device": {"device": pendant, "target": mill, "mode": "pinned"}})
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.camera")
    page.wait_for_timeout(2500)
    w.put_on(w.item("endmill_3mm"), mill)
    w.select(mill)
    page.click("[data-testid=item-power]")
    w.wait("running mill", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running")
    session = w.session()
    url = next(u["url"] for b in w.get("/boards")["items"] if b["session_id"] == session for u in b["urls"] if u["url"].startswith("ws"))

    def ready():
        try:
            with connect(url.rstrip("/") + "/command", open_timeout=5) as sock:
                sock.send("version\n")
                return sock.recv(timeout=5)
        except (OSError, TimeoutError):
            return False

    w.wait("powered mill command socket", ready, 90)
    w.select(mill)
    w.screenshot("before")
    finish = capture(w)
    try:
        page.click("[data-testid=item-machine-view]")
        page.wait_for_function("() => window.__workshop.camera().ready")
        page.wait_for_timeout(900)
        page.wait_for_function("() => !!window.__workshop.camera().tip", timeout=15000)
        w.check(camera()["targets"] >= 3, "machine, cutter and pendant in foreground", location=w.items()[pendant]["location"])
        w.check(camera()["item"] == mill, "entered the powered mill", camera=camera())
        w.screenshot("front")
        for width, height in [(1280, 720), (720, 1080)]:
            page.set_viewport_size({"width": width, "height": height})
            for dock in [False, True]:
                if dock:
                    page.keyboard.press("c")
                    page.wait_for_selector("[data-testid=control-dock]")
                page.wait_for_timeout(550)
                sample = camera()
                left, right, top, bottom = sample["margins"]
                error = max(abs(left-right), abs(top-bottom))
                w.check(error <= 2 and min(sample["margins"]) >= 0, "projected margin balance", size=[width, height], dock=dock, error=error, camera=sample)
                if dock:
                    grip = page.locator('[aria-label="Control screen width"]').bounding_box()
                    page.mouse.move(grip["x"] + 2, grip["y"] + 100)
                    page.mouse.down()
                    page.mouse.move(grip["x"] - 60, grip["y"] + 100, steps=6)
                    page.mouse.up()
                    w.screenshot(f"dock-{width}")
                    page.click("[data-testid=control-dock-close]")
        page.set_viewport_size({"width": 1280, "height": 720})
        page.wait_for_timeout(350)
        box = page.locator("[data-testid=workshop-canvas]").bounding_box()
        x, y, _ = camera()["tip"]
        page.mouse.dblclick(box["x"] + x, box["y"] + y - 2)
        page.wait_for_timeout(450)
        w.screenshot("double")
        w.check(camera()["mode"] == "detail" and camera()["field_mm"] < 15, "native double-click on combined spindle tip", camera=camera())
        page.keyboard.press("Home")
        page.wait_for_timeout(450)
        for _ in range(24):
            page.keyboard.press("d")
            page.wait_for_timeout(95)
            if page.locator('button[aria-label="Focus Tool tip"]').count():
                break
        w.check(page.locator('button[aria-label="Focus Tool tip"]').count() == 1, "selected finite tip")

        page.keyboard.press("Enter")
        page.wait_for_timeout(500)
        w.check(camera()["mode"] == "detail", "component inspection", camera=camera())
        w.screenshot("detail")
        page.mouse.move(640, 360)
        for _ in range(16):
            page.keyboard.press("+")
        page.wait_for_timeout(350)
        w.check(abs(camera()["field_mm"] - 2) < 0.001, "two millimetre field", camera=camera())
        w.screenshot("tiny")
        page.keyboard.press("Shift+j")
        page.keyboard.press("c")
        page.wait_for_selector("[data-testid=control-dock]")
        page.wait_for_timeout(400)
        w.screenshot("tiny-dock")
        page.click("[data-testid=control-dock-close]")
        page.mouse.move(640, 360)
        for _ in range(12):
            page.mouse.wheel(0, 120)
            page.wait_for_timeout(45)
        page.wait_for_timeout(400)
        remembered = camera()
        page.keyboard.press("f")
        page.wait_for_timeout(500)
        w.check(camera()["mode"] == "follow", "tool tracking enabled", camera=camera(), reason=page.locator('[aria-label="Follow tool"]').get_attribute("title"))
        session = w.session()
        tip = lambda: w.get(f"/sessions/{session}/state")["machine"]["tool"]["tip_mm"]
        before = tip()
        with connect(url.rstrip("/") + "/command", open_timeout=10) as sock:
            for line in ("G91", "G0 X10 F600", "G90"):
                ask(sock, line)
            w.wait("firmware move", lambda: abs(tip()[0]-before[0]) > 1, 45)
        page.wait_for_timeout(1000)
        w.check(camera()["mode"] == "follow", "follow remained active during firmware motion", before=before, after=tip(), camera=camera())
        page.keyboard.press("c")
        page.wait_for_selector("[data-testid=control-dock]")
        page.wait_for_timeout(700)
        sample = camera()
        x, y, z = sample["tip"]
        w.check(0 <= x <= sample["free"] and 0 <= y <= sample["height"] and abs(z) < 1, "tip visible beside dock", camera=sample)
        w.screenshot("follow")
        page.click("[data-testid=control-dock-close]")
        page.click('button[aria-label^="Next machine "]')
        page.wait_for_timeout(650)
        w.check(camera()["item"] == other, "direct switch to rotary machine", camera=camera())
        w.screenshot("rotary")
        for _ in range(20):
            page.keyboard.press("PageUp")
            page.wait_for_timeout(60)
            page.keyboard.press("PageDown")
            page.wait_for_timeout(60)
        page.keyboard.press("PageUp")
        page.wait_for_timeout(800)
        returned = camera()
        w.check(returned["item"] == mill and returned["mode"] == "free" and math.isclose(remembered["ratio"], returned["ratio"], rel_tol=1e-5), "manual viewpoint survived tracking and switches", saved=remembered, actual=returned)
        page.keyboard.press("f")
        page.wait_for_timeout(500)
        w.check(camera()["mode"] == "follow", "follow before board shutdown")
        board = w.items()[mill]["kind"]["machine"]["board_ids"][0]
        # Actually end the source of snapshots before measuring the expiry deadline.
        post(f"/boards/{board}/stop", {})
        commands({"set_power": {"item_id": mill, "on": False}})
        page.wait_for_function("() => window.__workshop.camera().mode === 'free'", timeout=2500)
        w.check(camera()["mode"] == "free", "disconnected follow", camera=camera())
        page.keyboard.press("Home")
        page.wait_for_timeout(500)
        for _ in range(20):
            page.keyboard.press("j")
        page.keyboard.press("Shift+l")
        page.wait_for_timeout(500)
        rear = camera()
        page.keyboard.press("Escape")
        page.wait_for_timeout(800)
        position = w.items()[mill]["location"]["surface"]
        position.update(x_mm=position["x_mm"] + (40 if position["x_mm"] < 750 else -40), yaw_deg=90)
        commands({"move_item": {"item_id": mill, "to": {"surface": position}}})
        w.check(w.items()[mill]["location"]["surface"]["yaw_deg"] == 90, "moved and rotated mill")

        def reopen():
            page.reload()
            page.wait_for_function("() => !!window.__workshop?.camera")
            page.wait_for_timeout(1500)
            w.select(mill)
            page.click("[data-testid=item-machine-view]", timeout=10000)
            page.wait_for_function("() => window.__workshop.camera().ready", timeout=10000)
            page.wait_for_timeout(900)
            return camera()

        restored = reopen()
        w.check(math.dist(restored["local"], rear["local"]) < 0.0001 and math.dist(restored["direction"], rear["direction"]) < 0.00174,
                "rear view restored from disk", saved=rear, actual=restored)
        w.screenshot("rear")
        page.keyboard.press("Home")
        page.wait_for_timeout(500)
        page.keyboard.press("Escape")
        page.wait_for_timeout(800)
        reset = reopen()
        w.check(reset["ratio"] == 1 and abs(reset["direction"][0]) < 0.001 and reset["direction"][2] > 0, "Home survived reload", camera=reset)
        w.screenshot("reset")
        page.keyboard.press("Escape")
        page.wait_for_timeout(900)
        end = camera()
        w.check(not end.get("item") and not end["targets"] and not end["hidden"] and not end["faded"] and not end["ghosts"], "ordinary room restored", camera=end)
        w.screenshot("after")
        page.emulate_media(reduced_motion="reduce")
        reopen()
        page.keyboard.press("PageDown")
        page.wait_for_timeout(75)
        next_view = camera()
        page.wait_for_timeout(500)
        w.check(next_view["item"] == other and math.dist(next_view["eye"], camera()["eye"]) < 1e-8, "reduced motion switch", camera=next_view)
        page.keyboard.press("Escape")
        page.wait_for_timeout(500)
        w.check(not camera()["targets"] and not camera()["ghosts"], "second exit restores room")

        # Synthetic visual fixture only. Do not edit the firmware, machine file or workshop.
        machine_id = w.items()[mill]["kind"]["machine"]["machine_id"]
        definition = w.get("/machines/" + machine_id)
        spindle = next(link for link in definition["tree"]["links"] if link["link_id"] == "z_slide")
        cutter = next(v for v in spindle["visual"] if v["offset"]["translation"] == [0, 0, -29] and "cylinder" in v["shape"])
        spindle["visual"] = [v for v in spindle["visual"] if v["offset"]["translation"][2] >= -18]
        cutter["shape"]["cylinder"]["radius"] = 0.25
        cutter["material_name"] = "cutter"
        spindle["visual"].append(cutter)
        page.route("**/machines/" + machine_id, lambda route: route.fulfill(json=definition))
        reopen()
        for _ in range(25):
            page.keyboard.press("d")
            page.wait_for_timeout(90)
            if page.locator('button[aria-label="Focus Tool tip"]').count():
                break
        page.keyboard.press("Enter")
        page.wait_for_timeout(300)
        for _ in range(16):
            page.keyboard.press("+")
        page.wait_for_timeout(300)
        w.screenshot("synthetic-half-mm")
        w.check(camera()["mode"] == "detail" and abs(camera()["field_mm"] - 2) < 0.001, "synthetic 0.5 mm cutter", camera=camera())
        page.keyboard.press("Home")
        page.keyboard.press("Escape")
        page.wait_for_timeout(400)
        w.check(not camera()["targets"] and not camera()["ghosts"], "final exit restores room")
    finally:
        finish()
    w.check(not failures, "network requests completed", failures=failures)
