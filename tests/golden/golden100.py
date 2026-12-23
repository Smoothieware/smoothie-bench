"""Rotate a formation on a real bench and race a stale browser history request."""
from uuid import uuid4
from placement_adapter import capture_room, verify_contact


def run(w):
    page = w.page
    w.order(["caliper_150"] * 3)
    w.open_parcels()
    path = "/workshops/default"
    url = w.api_url + path
    state = lambda: w.get(path)
    items = w.items()
    ids = sorted(key for key, row in items.items() if row["catalogue_id"] == "caliper_150")
    w.check(len(ids) == 3, "three individual calipers", ids=ids)
    slot = state()["slots"][0]["slot_id"]
    def pose(x, y):
        return {"surface": dict(slot=slot, x_mm=x, y_mm=y, yaw_deg=0, stacked_on=None)}
    def positions():
        rows = w.items()
        return {key: rows[key]["location"] for key in ids}
    def apply(client, action):
        response = client.post(url + "/commands", data={"command_id": str(uuid4()), "commands": [action]})
        assert response.ok, response.text()
    roots = [[key, items[key]["location"], pose(x, 500)] for key, x in zip(ids, (750, 1125, 1500))]
    apply(page.request, {"move_formation": {"roots": roots}})
    page.reload()
    page.wait_for_function("() => !!window.__workshop")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(2000)
    capture_room(page)
    page.evaluate("""async () => {
        const url = performance.getEntriesByType('resource').find(e => new URL(e.name).pathname.endsWith('/sound/index.ts')).name;
        const {bench_sound} = await import(url);
        const play = bench_sound.play.bind(bench_sound);
        window.contactCues = [];
        bench_sound.play = (cue, ...args) => {
            const played = play(cue, ...args);
            if (played && cue === 'metal_contact') contactCues.push(cue);
            return played;
        };
    }""")
    before = positions()
    revision = state()["revision"]
    writes = []
    page.on("request", lambda r: writes.append(r.post_data_json) if r.url.endswith("/commands") else None)
    for index, key in enumerate(ids):
        x, y, _ = w._canvas_xy(key)
        if index:
            page.keyboard.down("Shift")
        page.mouse.click(x, y)
        page.keyboard.up("Shift")
        page.wait_for_timeout(400)
    page.wait_for_selector("[data-testid=group-bar]", timeout=4000)
    w.screenshot("selected")
    x, y, _ = w._canvas_xy(ids[1])
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(350, 370, steps=8)
    page.wait_for_timeout(450)
    blocked = page.evaluate("window.__workshop.placement().hand.proposal")
    w.check(bool(blocked["reason"]), "the left follower crosses the edge", reason=blocked["reason"])
    w.screenshot("blocked")
    page.mouse.up()
    page.wait_for_timeout(600)
    w.check(not writes and positions() == before and state()["revision"] == revision, "rejected group left all three in place")
    w.check(page.evaluate("contactCues.length") == 0, "a rejected placement plays no successful contact")
    x, y, _ = w._canvas_xy(ids[1])
    page.mouse.move(x, y)
    page.mouse.down()
    page.evaluate("window.originalContact = testRoom.hand.pressed.local.clone()")
    page.mouse.move(x, y + 50, steps=8)
    page.mouse.wheel(0, 40)
    page.wait_for_timeout(500)
    w.screenshot("turn")
    preview = page.evaluate("window.__workshop.placement().hand")
    w.check(len(preview["members"]) == 3, "three tools in hand", preview=preview)
    shadow = page.evaluate("""() => {
        const shadow = testRoom.hand.carry.shadow;
        return shadow && { opacity: shadow.material.opacity, planes: shadow.material.clippingPlanes?.length, y: shadow.position.y };
    }""")
    w.check(shadow and shadow["planes"] == 4 and 0.08 <= shadow["opacity"] <= 0.28,
            "the carry shadow is clipped by the receiving bench", shadow=shadow)
    page.mouse.up()
    w.wait("one group move", lambda: writes and state()["revision"] > revision, 10)
    after = positions()
    w.check(len(writes) == 1 and state()["revision"] == revision + 1, "one formation command", writes=writes)
    submitted = writes[0]["commands"][0]["move_formation"]["roots"]
    w.check(submitted == preview["proposal"]["roots"] and {key: target for key, _, target in submitted} == after and
            all(p["surface"]["yaw_deg"] == 15 for p in after.values()), "all three match the preview", poses=after)
    verify_contact(w, ids[1], preview, (x, y+50), writes)
    w.check(page.evaluate("contactCues.length") == 1, "an accepted formation plays one metal contact")
    for direction, expected in (("undo", before), ("redo", after), ("undo", before)):
        page.click(f"[data-testid=workshop-{direction}]", timeout=5000)
        w.wait(direction, lambda: positions() == expected, 10)
    stale = state()["revision"]
    second = page.context.browser.new_page()
    try:
        apply(second.request, {"move_item": {"item_id": ids[1], "to": pose(1125, 550)}})
    finally:
        second.close()
    conflict = page.request.post(url + "/undo", headers={"If-Match": f'"rev-{stale}"'})
    current = state()
    w.check(conflict.status == 409 and current["revision"] == stale + 1 and
            positions()[ids[1]] == pose(1125, 550) and current["history"][1] is None,
            "stale undo leaves the concurrent move intact and redo cleared", status=conflict.status, history=current["history"])
    w.screenshot("diverged")
    w.check(not w.errors, "no browser errors", errors=w.errors)
