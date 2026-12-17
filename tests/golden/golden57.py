"""Golden scenario 57: a pointer-only walk on a mill with the side panel never used: unpack, drag on, switch on, clamp, load the cutter, zero, cut."""


def run(w) -> None:
    page = w.page
    errors: list = []
    page.on("console", lambda message: errors.append(message.text) if message.type == "error" else None)
    stock_id = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    wanted = ["mill_desktop_3axis", "endmill_3mm", stock_id, "vise_machine_100_mm"]
    w.order(wanted)
    w.open_parcels()
    mill, tool, stock, vise = (w.item(i) for i in wanted)
    page.keyboard.press("Escape")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(3000)
    corner = page.locator("canvas").first.bounding_box()

    def at(name, owner=None):
        spot = page.evaluate("([n, o]) => window.__workshop.where(n, o ?? undefined)", [name, owner])
        return None if spot is None else (corner["x"] + spot["x"], corner["y"] + spot["y"])

    def item_at(item_id):
        spot = page.evaluate("id => window.__workshop.screen_position(id)", item_id)
        return corner["x"] + spot["x"], corner["y"] + spot["y"]

    def drag(item_id, target_id):
        page.mouse.move(*item_at(item_id))
        page.mouse.down()
        page.mouse.move(*item_at(target_id), steps=12)
        page.wait_for_timeout(1200)
        page.mouse.up()
        w.wait(f"{item_id} on the machine", lambda: "on_machine" in w.items()[item_id]["location"], 180)
        page.wait_for_timeout(1500)

    drag(vise, mill)
    drag(stock, mill)
    drag(tool, mill)
    w.check(True, "stock and cutter were dragged onto the mill with the pointer")
    rocker = at("power", mill)
    w.check(rocker is not None, "the mill's power rocker can be found on screen")
    page.mouse.move(*rocker, steps=8)
    page.wait_for_timeout(500)
    page.mouse.click(*rocker)
    page.wait_for_timeout(2500)
    if not w.items()[mill]["state"]["powered"]:
        page.mouse.click(*rocker)  # a first press can only select the machine
    w.wait("the session", w.session, 300)
    # A thing standing on a machine takes you into it, and so does the bed.
    page.keyboard.press("Escape")
    page.wait_for_timeout(6000)
    corner = page.locator("canvas").first.bounding_box()
    in_view = "() => window.__workshop.where('rail:vised') !== null"
    spots = [(dx, dy) for dy in (20, 35, 50, 65, 80, -25) for dx in (0, -45, 45)]
    for dx, dy in spots:
        x, y = item_at(stock)
        page.mouse.click(x + dx, y + dy)
        for _ in range(3):
            page.wait_for_timeout(1000)
            if page.evaluate(in_view):
                break
        if page.evaluate(in_view):
            break
    w.check(page.evaluate("() => window.__workshop.where('rail:vised') !== null"), "clicking the work area goes into the machine view")
    w.screenshot("machine-view")
    for tool_name, done in (("rail:vised", lambda: w.items()[stock]["state"].get("hold") == "vised"), ("rail:wrench", lambda: w.items()[tool]["state"]["tight"])):
        # The spindle hides the middle of a block seen from the front: find a pixel where the pointer is over the thing itself.
        target = stock if "wrench" not in tool_name else tool
        for _ in range(3):
            if done():
                break
            spot = at(tool_name)
            if spot is not None:  # a tool in the hand has left the rail
                page.mouse.click(*spot)
                page.wait_for_timeout(600)
                w.check(True, "rail click", cursor=page.evaluate("() => document.querySelector('canvas').style.cursor")[:60], spot=spot)
            x, y = item_at(target)
            found = None
            for dy in range(-120, 121, 6):
                for dx in range(-120, 121, 6):
                    if page.evaluate("([a, b]) => window.__workshop.under(a, b)", [x - corner["x"] + dx, y - corner["y"] + dy]) == target:
                        found = (x + dx, y + dy)
                        break
                if found:
                    break
            w.check(found is not None, "a pixel over the thing was found", target=target, found=found)
            page.mouse.move(*found)
            page.wait_for_timeout(500)
            w.check(True, "before stock click", cursor=page.evaluate("() => document.querySelector('canvas').style.cursor")[:60])
            page.mouse.click(*found)
            page.wait_for_timeout(1200)
            w.screenshot(f"after-use-{tool_name.split(':')[1]}")
            page.wait_for_timeout(1300)
        w.wait(f"{tool_name} to take effect", done, 120)
        page.keyboard.press("Escape")  # puts the tool in hand back on the rail
        page.wait_for_timeout(800)
    page.keyboard.press("Escape")
    page.keyboard.press("Escape")
    w.connect_control()
    w.home()
    piece = w.pieces()[0]
    corner_x, corner_y = piece["origin_in_machine_mm"][0], -piece["origin_in_machine_mm"][1] - 50
    for line in ("G90", "G0 Z-30 F900", f"G0 X{corner_x:.2f} Y{corner_y:.2f} F3000", "M400"):
        w.send(line)
    w.settle()
    w.send("G10 L20 P1 X0 Y0")
    w.send("G0 Z-40 F600")
    w.settle()
    w.send("G10 L20 P1 Z0")
    w.settle()
    w.run_program("slot.gcode", "G21\nG90\nG0 Z5\nG0 X-8 Y0\nM3 S10000\nG4 S3\nG1 Z-1 F600\nG1 X30 F600\nG0 Z5\nM5\n", 5)
    w.wait("the cut to start", lambda: w.pieces()[0]["removed_mm3"] > 0, 600)
    w.steady("the cut to finish", lambda: w.pieces()[0]["removed_mm3"])
    w.check(w.pieces()[0]["removed_mm3"] > 50, "the cut took material off the block", removed_mm3=w.pieces()[0]["removed_mm3"])
    w.close_computer()
    page.wait_for_timeout(1500)
    w.screenshot("room-after-cut")
    w.check(not [e for e in errors if "favicon" not in e], "no console errors", errors=errors[:3])
