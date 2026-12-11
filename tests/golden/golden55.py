"""Golden scenario 55: dragging a bench's name sideways moves the bench along the row."""


def run(w) -> None:
    def labels() -> list:
        return [slot["label"] for slot in w.get("/workshops/default")["slots"]]

    page = w.page
    page.click("[data-testid=bench-rename]")
    page.click("[data-testid=bench-copy]")
    w.wait("a copied bench", lambda: len(labels()) == 2, 120)
    before = labels()
    box = page.locator("[data-testid=workshop-focus]").bounding_box()
    x, y = box["x"] + box["width"] / 2, box["y"] + box["height"] / 2
    page.mouse.move(x, y)
    page.mouse.down()
    page.mouse.move(x + 100, y, steps=5)
    page.mouse.up()
    w.wait("the benches to swap", lambda: labels() == before[::-1], 120)
    w.check(True, "dragging the name moves the bench right", before=before, after=labels())
    w.screenshot("after-drag")
