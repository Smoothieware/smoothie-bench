"""Golden scenario 44: drag a block of stock with the pointer straight onto a mill."""


def run(w) -> None:
    stock_id = next(e["id"] for e in w.catalogue if e["name"] == "Aluminium 6061 block 100 x 100 x 20")
    w.order(["mill_desktop_3axis", stock_id])
    w.open_parcels()
    mill, stock = w.item("mill_desktop_3axis"), w.item(stock_id)
    page = w.page
    page.keyboard.press("Escape")
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("1")
    page.wait_for_timeout(3000)
    corner = page.locator("canvas").first.bounding_box()

    def at(item_id):
        p = page.evaluate("id => window.__workshop.screen_position(id)", item_id)
        return corner["x"] + p["x"], corner["y"] + p["y"]

    page.mouse.move(*at(stock))
    page.mouse.down()
    page.mouse.move(*at(mill), steps=12)
    page.wait_for_timeout(1500)
    w.screenshot("over-the-mill")
    page.mouse.up()
    w.wait("the stock on the mill", lambda: "on_machine" in w.items()[stock]["location"], 120)
    location = w.items()[stock]["location"]["on_machine"]
    w.check(location["machine"] == mill, "dragging onto the machine fits the stock to it", location=location)
    page.wait_for_timeout(2000)
    w.screenshot("fitted")
    w.select(mill)
    page.click("[data-testid=item-power]")
    chip = page.locator("[data-testid=hud-machine]")
    chip.wait_for(timeout=180_000)
    page.keyboard.press("Escape")
    chip.click()
    w.wait("the chip to select the machine", lambda: page.locator("[data-testid=item-power]").count() == 1, 60)
    w.check("on" in chip.inner_text(), "a running machine has a chip that leads back to it", chip=chip.inner_text())
