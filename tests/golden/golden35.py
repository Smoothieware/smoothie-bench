"""Golden scenario 35: a keyboard-only run. No mouse click or test hook is used to act: keys only."""


def run(w) -> None:
    page = w.page
    page.wait_for_selector("[data-testid=workshop-page]", timeout=300_000)
    page.wait_for_timeout(3000)
    page.focus("[data-testid=workshop-page]")
    panel = page.locator("[data-testid=workshop-item-panel]")

    def walk_to(catalogue_id: str) -> None:
        for _ in range(40):
            page.focus("[data-testid=workshop-page]")
            page.keyboard.press("n")
            page.wait_for_timeout(500)
            if panel.count() and catalogue_id in panel.inner_text():
                return
        raise AssertionError(f"N never reached {catalogue_id}")

    def tab_to(testid: str) -> None:
        for _ in range(200):
            if page.evaluate("() => document.activeElement?.closest('[data-testid]')?.getAttribute('data-testid')") == testid:
                return
            page.keyboard.press("Tab")
        raise AssertionError(f"Tab never reached {testid}")

    walk_to("laptop")
    page.keyboard.press("Enter")
    page.wait_for_timeout(1500)
    # A shut laptop opens first; the next press goes into its screen.
    if not page.locator("[data-testid=computer-close]").count():
        page.keyboard.press("Enter")
    w.wait("the computer", lambda: page.locator("[data-testid=computer-close]").count() == 1, 60)
    page.wait_for_timeout(1000)
    if page.locator("[data-testid=icon-browser]").is_visible():
        tab_to("icon-browser")
        page.keyboard.press("Enter")
    tab_to("shop-search")
    page.keyboard.type("Digital calipers")
    page.wait_for_timeout(1000)
    before = len(w.items())
    tab_to("order-caliper_150")
    page.keyboard.press("Enter")
    w.wait("the parcel", lambda: len(w.items()) > before, 120)
    if page.locator("[data-testid=computer-close]").count():
        page.keyboard.press("Escape")
    page.wait_for_timeout(1500)
    # A delivery may bring its parcel up close by itself; otherwise walk to it and take it up.
    is_close = lambda: page.locator("[data-testid=unbox]").count() > 0
    for _ in range(10):
        if is_close():
            break
        page.wait_for_timeout(500)
    if not is_close():
        walk_to("parcel")
        page.keyboard.press("Enter")
    w.wait("the parcel to be taken up", lambda: page.locator("[data-testid=unbox]").count() > 0, 120)
    page.keyboard.press("Enter")
    w.wait("the calipers", lambda: any(i["catalogue_id"] == "caliper_150" for i in w.items().values()), 120)
    page.wait_for_timeout(2000)
    walk_to("caliper_150")
    page.keyboard.press("Delete")
    caliper = lambda: next(i for i in w.items().values() if i["catalogue_id"] == "caliper_150")
    w.wait("the trash", lambda: caliper()["location"] == "trash", 60)
    page.focus("[data-testid=workshop-page]")
    page.keyboard.press("Control+z")
    w.wait("undo to bring it back", lambda: caliper()["location"] != "trash", 60)
    w.screenshot("keyboard")
    w.check(True, "ordered, unboxed, selected, trashed and restored with keys only")
