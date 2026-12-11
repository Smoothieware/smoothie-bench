"""Golden scenario 33: the shop's browser has an address bar, back and forward, bookmarks and an offline page."""


def run(w) -> None:
    w.computer("browser")
    page = w.page
    address = lambda: page.input_value("[data-testid=browser-address]")
    page.click("[data-testid=bookmark-orders]")
    w.wait("the orders page", lambda: address() == "robosprout.shop/orders", 60)
    page.click("[data-testid=browser-back]")
    w.wait("the shop front", lambda: address() == "robosprout.shop/", 60)
    page.click("[data-testid=browser-forward]")
    w.wait("orders again", lambda: page.locator("[data-testid=shop-orders-list]").count() == 1, 60)
    page.fill("[data-testid=browser-address]", "example.com")
    page.press("[data-testid=browser-address]", "Enter")
    w.wait("the offline page", lambda: page.locator("[data-testid=browser-offline]").count() == 1, 60)
    w.screenshot("offline")
    page.click("[data-testid=browser-home]")
    w.wait("the shop again", lambda: page.locator("[data-testid=shop-search]").count() == 1, 60)
    w.check(True, "the browser navigates and refuses outside addresses")
    first = page.locator("[data-testid^=product-]").first
    first.click()
    preview = page.locator("[data-testid=product-preview]")
    w.wait("the 3D preview", lambda: preview.count() == 1, 60)
    before = preview.get_attribute("data-turn")
    preview.press("ArrowRight")
    w.wait("the preview to turn", lambda: preview.get_attribute("data-turn") != before, 30)
    w.screenshot("preview")
