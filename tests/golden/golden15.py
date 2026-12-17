"""Golden scenario 15: the room itself: rename a bench; its name plate is drawn."""


def run(w) -> None:
    def label() -> str:
        return w.get("/workshops/default")["slots"][0]["label"]

    w.page.click("[data-testid=bench-rename]")
    w.page.fill("[data-testid=bench-name-input]", "Milling bench")
    w.page.press("[data-testid=bench-name-input]", "Enter")
    w.wait("the new bench name", lambda: label() == "Milling bench", 60)
    w.page.wait_for_timeout(3000)
    w.check("Milling bench" in w.page.inner_text("[data-testid=workshop-focus]"), "a bench can be renamed", shown=w.page.inner_text("[data-testid=workshop-focus]"))
    w.screenshot("bench-name-lamp")
    w.screenshot("one-bench-toolbar")

    def laptop() -> dict:
        return next((item["location"]["surface"] for item in w.items().values() if "surface" in item["location"]), {})

    before = laptop()
    lx, ly, _ = w._canvas_xy(next(key for key, item in w.items().items() if "surface" in item["location"]))
    w.page.mouse.move(lx, ly)
    w.page.mouse.down()
    w.page.mouse.move(700, 480, steps=8)
    w.page.mouse.wheel(0, 40)
    w.page.mouse.wheel(0, 40)
    w.page.wait_for_timeout(500)
    w.page.mouse.up()
    w.wait("the dragged laptop to move", lambda: laptop().get("x_mm") != before.get("x_mm"), 60)
    w.check(round(laptop()["yaw_deg"]) == 30, "the wheel turns a held item and the drop keeps it", before=before, after=laptop())
    w.page.wait_for_timeout(1500)
    w.screenshot("turned-laptop")

    def slots() -> int:
        return len(w.get("/workshops/default")["slots"])

    w.page.click("[data-testid=workshop-row]")
    w.check("Whole row, 1" in w.page.inner_text("[data-testid=workshop-focus]"), "the whole row can be shown")
    for count in (2, 3):
        w.page.click("[data-testid=workshop-add-right]")
        w.wait(f"{count} benches", lambda: slots() == count, 60)
    w.page.wait_for_timeout(3000)
    w.check("Whole row, 3" in w.page.inner_text("[data-testid=workshop-focus]"), "the row view counts new benches")
    w.screenshot("whole-row")
    w.page.keyboard.press("Escape")
    w.wait("Escape to return to one bench", lambda: "overview" in w.page.inner_text("[data-testid=workshop-focus]"), 30)
    w.page.mouse.move(640, 400)
    w.page.mouse.wheel(0, 300)
    w.wait("the wheel to zoom out to the row", lambda: "Whole row" in w.page.inner_text("[data-testid=workshop-focus]"), 30)
    w.page.mouse.wheel(0, -300)
    w.wait("the wheel to zoom back in", lambda: "overview" in w.page.inner_text("[data-testid=workshop-focus]"), 30)
    w.page.keyboard.press("m")
    w.wait("M to show the row", lambda: "Whole row" in w.page.inner_text("[data-testid=workshop-focus]"), 30)
    w.check(True, "M, the wheel and Escape move between one bench and the row")
    w.page.keyboard.press("g")
    w.wait("G to turn the grid on", lambda: "grid 50 mm" in w.page.inner_text("[data-testid=workshop-focus]"), 30)
    w.check(True, "G toggles the grid snap")
