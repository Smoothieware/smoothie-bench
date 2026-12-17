"""Measure off-centre rotation and the physical contour of a long narrow tool."""
from placement_adapter import capture_room, verify_contact


def run(w):
    page = w.page
    w.order(["caliper_150"])
    w.open_parcels()
    item = w.item("caliper_150")
    size = next(entry["size_mm"] for entry in w.catalogue if entry["id"] == "caliper_150")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(2000)
    capture_room(page)
    writes = []
    page.on("request", lambda r: writes.append(r.post_data_json) if r.url.endswith("/commands") else None)
    x, y, box = w._canvas_xy(item)
    dx, dy = page.evaluate("""([x,y,id]) => {
        for (const dx of [35,-35,28,-28,20,-20]) for (let dy=-6;dy<=6;dy++)
            if (__workshop.hit_names(x+dx,y+dy).some(n => n.includes("item:"+id))) return [dx,dy];
        throw Error('Cannot reach a handle');
    }""", [x-box["x"], y-box["y"], item])
    page.mouse.move(x+dx, y+dy)
    page.mouse.down()
    page.evaluate("window.originalContact = testRoom.hand.pressed.local.clone()")
    page.mouse.move(740, 410, steps=9)
    page.mouse.wheel(0, 80)
    page.wait_for_timeout(400)
    preview = page.evaluate("window.__workshop.placement().hand")
    measured = page.evaluate("""id => {
        const mesh = testRoom.hand.carry.marks.get(id).mesh;
        mesh.geometry.computeBoundingBox();
        const extent = mesh.geometry.boundingBox.getSize(mesh.position.clone());
        return [extent.x,extent.z].map(v => 1000*v*468/512);
    }""", item)
    w.check(all(abs(got-want) < 0.1 for got, want in zip(measured, size[:2])),
            "decal outline matches tool edges", dimensions=measured, catalogue=size)
    w.screenshot("handle")
    page.mouse.up()
    w.wait("single exact placement", lambda: w.items()[item]["location"] == preview["proposal"]["roots"][0][2], 10)
    verify_contact(w, item, preview, (740, 410), writes)
