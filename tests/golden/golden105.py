"""Remove the real support in a disposable room and present the new snapshot during a drag."""
from uuid import uuid4

from placement_adapter import capture_room


def run(w):
    page = w.page
    material = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    w.order([material, material])
    w.open_parcels()
    base, top = [key for key, row in w.items().items() if row["catalogue_id"] == material]
    def apply(commands):
        response = page.request.post(w.api_url + "/workshops/default/commands", data={
            "command_id": str(uuid4()), "commands": commands})
        assert response.ok, response.text()
    centre = w.items()[base]["location"]["surface"]
    centre.update(x_mm=1200, y_mm=500, yaw_deg=0)
    apply([{"move_item": {"item_id": base, "to": {"surface": centre}}},
           {"move_item": {"item_id": top, "to": {"surface": dict(centre, x_mm=850)}}}])
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.placement")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(2100)
    capture_room(page)
    writes = []
    page.on("request", lambda r: writes.append(r.url) if r.url.endswith("/commands") else None)
    # Change only the prospective receiver while the source stays put.
    x, y, _ = w._canvas_xy(top)
    bx, by, _ = w._canvas_xy(base)
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(bx, by, steps=8)
    page.wait_for_timeout(300)
    sample = page.evaluate("window.__workshop.placement()")
    assert sample["hand"]["proposal"]["roots"][0][2]["surface"]["stacked_on"] == base, sample
    apply([{"move_item": {"item_id": base, "to": {"surface": dict(centre, x_mm=1450)}}}])
    snapshot = w.get("/workshops/default")
    page.evaluate("shop => testRoom.sync(shop, testRoom.last_sync.catalogue, testRoom.last_sync.cables)", snapshot)
    result = page.evaluate("window.__workshop.placement()")
    page.mouse.up()
    w.check(not writes and result == dict(hand=None, owner=None, phase="idle", helpers=0)
            and w.items()[top]["location"]["surface"]["x_mm"] == 850,
            "a moved destination cancels without changing the source", result=result)
    apply([{"move_item": {"item_id": base, "to": {"surface": centre}}},
           {"move_item": {"item_id": top, "to": {"surface": dict(centre, stacked_on=base)}}}])
    page.evaluate("shop => testRoom.sync(shop, testRoom.last_sync.catalogue, testRoom.last_sync.cables)", w.get("/workshops/default"))
    page.wait_for_timeout(750)
    x, y, _ = w._canvas_xy(top)
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x + 95, y + 34, steps=6)
    sample = page.evaluate("window.__workshop.placement()")
    assert sample["hand"]["members"] == [top], sample
    pointer = sample["owner"]["pointer_id"]
    apply([{"delete_item": {"item_id": base}}])
    snapshot = w.get("/workshops/default")
    page.evaluate("shop => testRoom.sync(shop, testRoom.last_sync.catalogue, testRoom.last_sync.cables)", snapshot)
    result = page.evaluate("window.__workshop.placement()")
    captured = page.evaluate("id => testRoom.canvas.hasPointerCapture(id)", pointer)
    page.mouse.move(x + 120, y + 44)
    page.mouse.up()
    page.wait_for_timeout(500)
    w.check(not captured and not writes and result == dict(hand=None, owner=None, phase="idle", helpers=0)
            and w.items()[top]["location"]["surface"]["stacked_on"] is None,
            "support deletion cancels drag and keeps the fallen block", result=result, writes=writes)
    # Synthetic slow-drag samples of the same cached grid used by the live room.
    samples = page.evaluate("""async () => {
        const { DrawerGrid } = await import('/src/workshop/drawer_grid.ts');
        return [false, true].map(peg => {
            const pitch = peg ? 20 : 10;
            const obstacles = [];
            for (let x=0; x<2000; x+=pitch) for (let y=0; y<600; y+=pitch) {
                if (!peg && x%100===0) continue;
                obstacles.push({x,y,hw:pitch/2,hd:pitch/2});
            }
            const grid = new DrawerGrid({inner:{x:2000,y:600}, width:pitch, depth:pitch, pitch, peg, obstacles});
            const start = performance.now();
            let found = 0;
            for (let i=0;i<2000;i++) if (grid.nearest({x:i,y:300})) found++;
            return {peg, found, ms:performance.now()-start};
        });
    }""")
    w.check([v["found"] for v in samples] == [2000, 0], "crowded drawer and full pegboard queries", samples=samples)
