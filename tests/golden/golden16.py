"""Golden scenario 16: dragging an item switches surfaces and benches at the view's edges; zoom and reset view."""


def run(w) -> None:
    def focus() -> str:
        return w.page.inner_text("[data-testid=workshop-focus]")

    def laptop() -> dict:
        location = next(item["location"] for item in w.items().values() if item["catalogue_id"] == "laptop")
        return location.get("surface") or location.get("wall") or {}

    w.page.click("[data-testid=workshop-add-right]")
    w.wait("two benches", lambda: len(w.get("/workshops/default")["slots"]) == 2, 60)
    w.page.wait_for_timeout(2000)
    w.screenshot("before-drag")
    lx, ly, _ = w._canvas_xy(next(key for key, item in w.items().items() if "surface" in item["location"]))
    w.page.mouse.move(lx, ly)
    w.page.mouse.down()
    w.page.mouse.move(640, 400, steps=5)
    w.page.mouse.move(640, 60, steps=5)
    w.wait("the top strip to switch to the wall", lambda: "wall" in focus(), 30)
    w.check(True, "holding at the top while dragging shows the wall")
    w.page.mouse.move(640, 400, steps=5)
    w.page.mouse.move(1255, 400, steps=5)
    w.wait("the right edge to pan to the next bench", lambda: "Bench 2" in focus(), 30)
    w.page.mouse.move(640, 400, steps=5)
    w.page.wait_for_timeout(2500)
    w.screenshot("carried-to-bench-2")
    w.page.mouse.move(640, 745, steps=5)
    w.wait("the bottom strip to return to the table", lambda: "surface" in focus(), 30)
    w.page.mouse.move(640, 400, steps=5)
    w.page.wait_for_timeout(2500)
    w.page.mouse.up()
    w.wait("the item to land on the other bench", lambda: laptop().get("slot") not in (None, "slot_1"), 60)
    w.check(True, "an item can be carried to another bench by the view edges", landed=laptop())

    w.page.wait_for_timeout(2000)
    w.page.mouse.move(640, 400)
    w.page.mouse.wheel(0, -400)
    w.page.mouse.wheel(0, -400)
    w.page.mouse.wheel(0, -400)
    w.page.wait_for_timeout(2000)
    w.screenshot("zoomed")
    w.page.click("[data-testid=workshop-reset-view]")
    w.page.wait_for_timeout(2000)
    w.screenshot("reset")

    w.page.keyboard.press("Escape")
    w.page.keyboard.press("Escape")
    w.page.keyboard.press("h")
    w.page.wait_for_timeout(1000)
    w.check(not w.page.is_visible("[data-testid=hud-strip]"), "H hides the controls")
    w.page.keyboard.press("h")
    w.wait("H to show the controls again", lambda: w.page.is_visible("[data-testid=hud-strip]"), 30)
    w.page.click("[data-testid=hud-dot-0]")
    w.wait("a dot to go to its bench", lambda: "Bench 1" in focus(), 30)
    # The packaged browser keeps downloads out of reach, so read the picture off the link instead.
    w.page.evaluate("() => { HTMLAnchorElement.prototype.click = function () { window.photo_link = [this.download, this.href.slice(0, 22), this.href.length]; }; }")
    w.page.click("[data-testid=hud-photo]")
    name, kind, size = w.page.evaluate("window.photo_link")
    w.check(name == "workshop.png" and kind == "data:image/png;base64," and size > 10_000, "the photo button saves a picture", characters=size)
