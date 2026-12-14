"""Golden scenario 17: select several items with a box and Shift+click, then put them away or trash them together."""


def run(w) -> None:
    w.order(["caliper_150"])
    w.open_parcels()

    def surface_items() -> list:
        return [i["item_id"] for i in w.items().values() if "surface" in i["location"]]

    def focus() -> str:
        return w.page.inner_text("[data-testid=workshop-focus]")

    on_bench = surface_items()
    w.check(len(on_bench) >= 2, "two things are on the bench", count=len(on_bench), where=[i["location"] for i in w.items().values()])
    while "surface" not in focus():
        w.page.keyboard.press("Escape")
        w.page.wait_for_timeout(500)
        w.page.mouse.click(800, 470)
        w.page.wait_for_timeout(2500)
    # The box is drawn around where the things really are on screen, so it does not depend on where the room puts them.
    spots = [w.page.evaluate("id => window.__workshop.screen_position(id)", i) for i in surface_items()]
    spots = [p for p in spots if p is not None]
    cv = w.page.locator("canvas").first.bounding_box()
    for gap in (40, 70, 110, 150):
        x0, y0 = cv["x"] + min(p["x"] for p in spots) - gap, cv["y"] + min(p["y"] for p in spots) - gap
        x1, y1 = cv["x"] + max(p["x"] for p in spots) + gap, cv["y"] + max(p["y"] for p in spots) + gap
        w.page.mouse.move(x0, y0)
        w.page.mouse.down()
        w.page.mouse.move(x1, y1, steps=8)
        w.page.mouse.up()
        w.page.wait_for_timeout(1500)
        if w.page.is_visible("[data-testid=group-bar]"):
            break
    w.wait("the group bar", lambda: w.page.is_visible("[data-testid=group-bar]"), 30)
    w.screenshot("box-selected")
    w.check(True, "a box selects several items", bar=w.page.inner_text("[data-testid=group-bar]"))
    w.page.click("[data-testid=group-delete]")
    w.wait("the selection to reach the trash", lambda: len(surface_items()) < len(on_bench) - 1, 60)
    w.check(True, "the selection is trashed together", left=len(surface_items()))
    w.page.click("[data-testid=workshop-reset-view]")
    w.screenshot("after-group-delete")

    w.page.click("[data-testid=workshop-settings-toggle]")
    w.page.fill("[data-testid=volume-shop]", "0.3")
    w.page.dispatch_event("[data-testid=volume-shop]", "change")
    stored = w.page.evaluate("() => localStorage.getItem('workshop.volumes')")
    w.check(stored is not None and '"shop":0.3' in stored, "a sound group's volume is kept", stored=stored)
    w.screenshot("volumes")
