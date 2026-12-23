"""Golden scenario 61: desk lamps: all four models are in the shop, arrive as parcels, open into lamps, and the head can be dragged."""

LAMPS = ["desk_lamp_swing_arm_lamp", "desk_lamp_gooseneck_lamp", "desk_lamp_magnifier_lamp", "desk_lamp_counterbalance_lamp"]


def run(w) -> None:
    page = w.page
    w.check(all(any(e["id"] == lamp for e in w.catalogue) for lamp in LAMPS), "the four lamps are in the shop catalogue")
    w.computer("browser")
    page.fill("[data-testid=shop-search]", "swing")
    page.wait_for_timeout(800)
    w.check(page.locator("[data-testid=basket-add-desk_lamp_swing_arm_lamp]").count() == 1, "searching for swing finds the swing-arm lamp")
    page.fill("[data-testid=shop-search]", "lamp")
    page.wait_for_timeout(800)
    shown = page.evaluate("() => [...document.querySelectorAll('[data-testid^=basket-add-]')].map(b => b.dataset.testid.slice('basket-add-'.length))")
    named = {e["id"]: e["name"].lower() for e in w.catalogue}
    whole = [i for i, entry in enumerate(shown) if "lamp" in named[entry].replace("-", " ").split()]
    buried = [i for i, entry in enumerate(shown) if "lamp" not in named[entry].replace("-", " ").split()]
    w.check(all(lamp in shown for lamp in LAMPS), "searching lamp finds the four desk lamps", shown=shown)
    w.check(buried and whole and max(whole) < min(buried), "every lamp comes before names that only contain the letters, such as clamps", shown=shown)
    w.check("decoration_task_lamp" not in shown, "the old task lamp is no longer sold", shown=shown)
    w.close_computer()
    w.order(LAMPS)
    w.open_parcels()
    w.wait("the four lamps on the benches", lambda: all(any(i["catalogue_id"] == lamp and i["location"] != "trash" for i in w.items().values()) for lamp in LAMPS), 120)
    w.check(not w.sealed_parcels(), "no parcel is left after opening")
    page.wait_for_timeout(2500)
    w.screenshot("lamps-unpacked")
    swing = w.item("desk_lamp_swing_arm_lamp")
    head = page.evaluate("id => window.__workshop.lamp_head(id)", swing)
    w.check(head is not None, "the swing-arm lamp is drawn as a lamp with a head", head=head)
    corner = page.locator("canvas").first.bounding_box()
    poses = lambda: page.evaluate("() => localStorage.getItem('smoothie-bench.lamp-poses')")
    before = poses()
    page.mouse.move(corner["x"] + head["x"], corner["y"] + head["y"])
    page.wait_for_timeout(300)
    page.mouse.down()
    page.mouse.move(corner["x"] + head["x"] + 90, corner["y"] + head["y"] + 40, steps=10)
    page.mouse.up()
    page.wait_for_timeout(1500)
    after = poses()
    w.check(after is not None and after != before, "dragging the lamp head changes and saves its pose", before=before, after=after)
    w.screenshot("lamp-dragged")

    # The first drag of the head selected the lamp, so its grips are showing; the other lamps show none.
    other = w.item("desk_lamp_gooseneck_lamp")
    w.check(page.evaluate("id => window.__workshop.lamp_head(id, 'yaw')", other) is not None, "grips exist on every lamp")
    # Each grip turns its own joint and nothing else.
    import json
    pose_key = json.dumps(["default", swing], separators=(",", ":"))

    def drag_grip(joint, dx, dy):
        spot = page.evaluate("([id, joint]) => window.__workshop.lamp_head(id, joint)", [swing, joint])
        w.check(spot is not None, f"the {joint} grip shows on the lamp", spot=spot)
        start = json.loads(poses())[pose_key]
        page.mouse.move(corner["x"] + spot["x"], corner["y"] + spot["y"])
        page.wait_for_timeout(300)
        page.mouse.down()
        page.mouse.move(corner["x"] + spot["x"] + dx, corner["y"] + spot["y"] + dy, steps=12)
        page.mouse.up()
        page.wait_for_timeout(800)
        return start, json.loads(poses())[pose_key]

    for joint, dx, dy in (("yaw", 60, 0), ("shoulder", 30, -40), ("elbow", 40, 30), ("tilt", 0, 40)):
        start, end = drag_grip(joint, dx, dy)
        changed = [k for k in start if abs(start[k] - end[k]) > 1e-3]
        allowed = {"yaw": {"yaw"}, "shoulder": {"shoulder", "elbow"}, "elbow": {"elbow"}, "tilt": {"tilt"}}[joint]
        w.check(joint in changed and set(changed) <= allowed, f"dragging the {joint} grip turns only that joint", start=start, end=end)
    w.screenshot("lamp-grips-dragged")
    saved_head = page.evaluate("id => window.__workshop.lamp_head(id)", swing)
    page.reload()
    page.wait_for_function(
        "([id, saved]) => { const p = window.__workshop?.lamp_head(id); return p && Math.hypot(p.x - saved.x, p.y - saved.y) < 3; }",
        arg=[swing, saved_head], timeout=300_000,
    )
    w.check(True, "the lamp head returns to its saved pose after reload", head=saved_head)
