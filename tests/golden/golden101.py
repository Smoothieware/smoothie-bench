"""A continuous wall, bench and open drawer trip with the same inventory id."""
def run(w):
    page = w.page
    w.order(["caliper_150"])
    w.open_parcels()
    item = w.item("caliper_150")
    location = lambda: w.items()[item]["location"]
    w.select(item)
    page.keyboard.press("m")
    page.keyboard.press("PageUp")
    w.wait("tool on wall", lambda: "wall" in location(), 10)
    page.keyboard.press("Enter")
    page.keyboard.press("2")
    page.wait_for_timeout(2100)
    w.screenshot("on-wall")

    trip(w, item)


def trip(w, item, mouse_only=False):
    page = w.page
    location = lambda: w.items()[item]["location"]
    def pick():
        x, y, box = w._canvas_xy(item)
        # Aim at visible metal, which can be a few pixels above the bounding centre on a hook.
        x, y = page.evaluate("""([x,y,id]) => {
            for (const dx of [0,-35,15,-20,35]) for (const dy of [0,-1,1,-2,2,-3,3,-4,4])
                if (window.__workshop.hit_names(x+dx,y+dy).some(n => n.includes("item:"+id))) return [x+dx,y+dy];
            throw Error("No pickable surface at " + [x,y]);
        }""", [x-box["x"], y-box["y"], item])
        page.mouse.move(x+box["x"], y+box["y"])
        page.mouse.down()
        return box

    def down():
        box = pick()
        page.mouse.move(640, box["y"] + box["height"] - 12, steps=12)
        page.wait_for_timeout(2200)

    if mouse_only:
        box = pick()
        # The close-up on a parcel returns to overview. Dwell at opposite edges
        # to reach the tabletop without a keyboard shortcut.
        page.mouse.move(640, box["y"] + 15, steps=10)
        page.wait_for_timeout(2000)
        page.mouse.move(640, box["y"] + box["height"] - 12, steps=12)
        page.wait_for_timeout(2200)
    else:
        down()
    page.mouse.move(660, 430, steps=10)
    initial = location()
    w.screenshot("first-preview")
    page.mouse.up()
    w.wait("same tool on bench", lambda: "surface" in location() and location() != initial, 10)
    placed = location()
    page.wait_for_timeout(800)
    w.screenshot("on-bench")
    down()
    page.mouse.wheel(0, 40)
    for y in range(190, 580, 35):
        page.mouse.move(640, y)
        page.wait_for_timeout(520)
        if page.evaluate("window.__workshop.drawer_open()") >= 0:
            break
    page.wait_for_timeout(1800)
    w.screenshot("drawer-open")
    hint = page.locator("[data-testid=room-hint]")
    for y in range(420, 670, 20):
        page.mouse.move(640, y)
        page.wait_for_timeout(100)
        if hint.count() and hint.inner_text().startswith("Drawer "):
            break
    w.screenshot("drawer-preview")
    page.mouse.up()
    w.wait("turn and store with the mouse", lambda: "drawer" in location(), 10)
    stored = location()
    w.check(stored["drawer"]["yaw_deg"] == (placed["surface"]["yaw_deg"] + 15) % 360, "drawer keeps the turn", stored=stored)
    page.wait_for_timeout(600)
    if not mouse_only:
        page.keyboard.press("Control+z")
        w.wait("keyboard undo to bench", lambda: location() == placed, 10)
        page.wait_for_selector("[data-testid=workshop-redo]:enabled", state="attached", timeout=6000)
        page.keyboard.press("Control+y")
        w.wait("keyboard redo into drawer", lambda: location() == stored, 10)
        page.wait_for_timeout(800)
        button = f'[data-testid=workshop-drawer-{stored["drawer"]["drawer"] + 1}]'
        if page.get_attribute(button, "aria-pressed") != "true":
            page.click(button)
            page.wait_for_timeout(1600)
        pick()
        page.mouse.move(580, 470, steps=5)
        assert page.evaluate("window.__workshop.placement().hand !== null")
        page.locator(button).evaluate("button => button.click()")
        page.wait_for_function("() => !window.__workshop.placement().owner", timeout=2500)
        assert page.evaluate("window.__workshop.placement().helpers === 0")
        page.mouse.up()
        page.wait_for_timeout(600)
        page.reload()
        page.wait_for_function("() => !!window.__workshop")
        page.focus("[data-testid=workshop-page]")
        page.keyboard.press("3")
        page.click(button, timeout=6000)
        page.wait_for_timeout(1800)
        w.check(location() == stored, "cancel, close and reload preserve the stored tool", item=item, location=location())
    box = pick()
    page.mouse.move(640, box["y"] + 12, steps=8)
    page.wait_for_timeout(2600)
    page.mouse.move(650, 435, steps=9)
    page.mouse.up()
    w.wait("same tool retrieved", lambda: "surface" in location(), 10)
    w.check(location()["surface"]["stacked_on"] is None, "free on bench", item=item, location=location())
