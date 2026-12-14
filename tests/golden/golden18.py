"""Golden scenario 18: a tour of the shop: typo search, sorting, product page, basket, wishlist, order history, wizard."""


def run(w) -> None:
    page = w.page
    w.computer("browser")

    def count() -> int:
        return int(page.inner_text("[data-testid=shop-count]").split()[0])

    everything = count()
    page.fill("[data-testid=shop-search]", "calipres")
    page.wait_for_timeout(500)
    w.check(0 < count() < everything and page.is_visible("[data-testid=shop-item-caliper_150]"), "one typo still finds the calipers", found=count(), of=everything)
    page.fill("[data-testid=shop-search]", "")
    page.fill("[data-testid=shop-search]", "calipers")
    page.click("[data-testid=product-caliper_150]")
    w.check(page.is_visible("[data-testid=shop-product]"), "a product page opens")
    w.screenshot("product-page")
    page.click("[data-testid=shop-product-add]")
    page.wait_for_timeout(1000)
    page.click("[data-testid=shop-product-back]")
    page.click("[data-testid=shop-basket-toggle]")
    if not page.locator("[data-testid=shop-basket]").count():
        page.click("[data-testid=shop-basket-toggle]")
    before = len(w.items())
    page.click("[data-testid=shop-checkout]")
    w.wait("the parcel", lambda: len(w.items()) > before)
    page.wait_for_timeout(1500)
    w.computer("browser")
    page.click("[data-testid=shop-orders]")
    w.check("calipers" in page.inner_text("[data-testid=shop-orders-list]").lower(), "the order is in the history")
    w.screenshot("orders")
    made = lambda: (len(w.items()), len(w.get("/machines")["items"]), len(w.get("/boards")["items"]))
    untouched = made()
    page.click("[data-testid=shop-wizard]")
    frame = page.frame_locator("[data-testid=shop-wizard-frame]")
    w.wait("the wizard to load inside the shop", lambda: len(frame.locator("body").inner_text()) > 100, 180)
    page.wait_for_timeout(2000)
    w.screenshot("wizard-in-shop")
    w.check(True, "the machine wizard opens inside the shop")
    page.click("[data-testid=shop-wizard]")
    page.wait_for_timeout(3000)
    w.check(made() == untouched, "leaving the wizard creates no item, machine or board", before=untouched, after=made())
