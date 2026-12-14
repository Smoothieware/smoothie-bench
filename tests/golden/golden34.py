"""Golden scenario 34: emulated touch (real browser touch events): tap selects, a resting finger opens the menu, a drag moves."""

POSITION = """id => { const box = document.querySelector('[data-testid=workshop-canvas]').getBoundingClientRect();
    const p = window.__workshop.screen_position(id); return [box.left + p.x, box.top + p.y]; }"""


def run(w) -> None:
    w.order(["caliper_150"])
    w.open_parcels()
    tool = w.item("caliper_150")
    cdp = w.page.context.new_cdp_session(w.page)
    cdp.send("Emulation.setTouchEmulationEnabled", {"enabled": True, "maxTouchPoints": 1})
    w.page.wait_for_timeout(3000)

    def touch(kind: str, point=None) -> None:
        cdp.send("Input.dispatchTouchEvent", {"type": kind, "touchPoints": [] if point is None else [{"x": point[0], "y": point[1]}]})

    x, y = w.page.evaluate(POSITION, tool)
    touch("touchStart", (x, y))
    touch("touchEnd")
    w.page.wait_for_timeout(1200)
    touch("touchStart", (x, y))  # the first tap selects; a second one on the same thing reads its card
    touch("touchEnd")
    w.page.wait_for_timeout(2500)
    w.wait("a tap to select the tool", lambda: "alipers" in w.page.inner_text("body"), 60)
    w.screenshot("tapped")
    x, y = w.page.evaluate(POSITION, tool)
    touch("touchStart", (x, y))
    w.wait("the menu from a resting finger", lambda: w.page.locator("[data-testid=item-menu]").count() == 1, 60)
    touch("touchEnd")
    w.page.click("[data-testid=item-menu] button:has-text('Cancel')")
    w.page.wait_for_timeout(1500)
    before = w.items()[tool]["location"]
    x, y = w.page.evaluate(POSITION, tool)
    touch("touchStart", (x, y))
    for step in range(1, 9):
        touch("touchMove", (x + step * 12, y))
        w.page.wait_for_timeout(120)
    touch("touchEnd")
    w.wait("the drag to move the tool", lambda: w.items()[tool]["location"] != before, 60)
    w.screenshot("dragged")
    w.check(True, "touch selects, opens the menu and drags")
