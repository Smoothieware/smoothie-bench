"""Golden scenario 42: the whole starter flow with keys only: order a mill and stock, unbox, load, power, home."""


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

    shown = lambda testid: page.locator(f"[data-testid={testid}]").count() > 0

    def activate(testid: str) -> None:
        tab_to(testid)
        page.keyboard.press("Enter")
        page.wait_for_timeout(1000)

    def open_app(app: str) -> None:
        walk_to("laptop")
        page.keyboard.press("Enter")
        page.wait_for_timeout(1500)
        # A shut laptop opens first; the next press goes into its screen.
        if not shown("computer-close"):
            page.keyboard.press("Enter")
        w.wait("the computer", lambda: shown("computer-close"), 60)
        page.wait_for_timeout(1000)
        activate(f"icon-{app}" if page.locator(f"[data-testid=icon-{app}]").is_visible() else f"task-{app}")

    block = "Aluminium 6061 block 100 x 100 x 20"
    stock_id = next(e["id"] for e in w.catalogue if e["name"] == block)
    mill_name = next(e["name"] for e in w.catalogue if e["id"] == "mill_desktop_3axis")
    open_app("browser")
    for wanted, name in (("mill_desktop_3axis", mill_name), (stock_id, block)):
        tab_to("shop-search")
        page.keyboard.press("Control+a")
        page.keyboard.type(name)
        page.wait_for_timeout(1000)
        activate(f"basket-add-{wanted}")
    if not shown("shop-basket"):
        activate("shop-basket-toggle")
    before = len(w.items())
    activate("shop-checkout")
    w.wait("the parcels", lambda: len(w.items()) > before, 120)
    w.wait("the computer to close", lambda: not shown("computer-close"), 60)
    have = lambda cid: any(i["catalogue_id"] == cid for i in w.items().values())
    for _ in range(4):
        if have("mill_desktop_3axis") and have(stock_id):
            break
        if page.locator("[data-testid=unbox]").count():
            pass  # the camera went to the delivery by itself
        elif shown("workshop-parcels"):
            page.focus("[data-testid=workshop-parcels]")
            page.keyboard.press("Enter")
        else:
            walk_to("parcel")
            page.keyboard.press("Enter")
        w.wait("the parcel to be taken up", lambda: page.locator("[data-testid=unbox]").count(), 120)
        page.keyboard.press("Enter")
        w.steady("the unpacking to finish", lambda: len(w.items()), quiet_s=8)
    w.check(have("mill_desktop_3axis") and have(stock_id), "mill and stock are unboxed")
    walk_to(stock_id)
    tab_to("put-on-machine")
    page.keyboard.press("ArrowDown")
    page.keyboard.press("Tab")
    mill = w.item("mill_desktop_3axis")
    w.wait("the stock on the mill", lambda: "on_machine" in w.items()[w.item(stock_id)]["location"], 120)
    walk_to("mill_desktop_3axis")
    activate("item-power")
    w.wait("the workpiece", w.pieces)
    open_app("control")
    w.wait("the control app to connect", lambda: page.inner_text("[data-testid=control-state]").lower().startswith("connected"))
    w.wait("home to be available", lambda: page.is_enabled("[data-testid=control-home]"), 120)
    activate("control-home")
    page.wait_for_timeout(5000)
    w.wait("homing to finish", lambda: page.is_enabled("[data-testid=control-home]"), 600)
    w.screenshot("homed")
    w.check("error" not in page.inner_text("[data-testid=control-console]").lower(), "powered and homed with keys only", mill=mill)
