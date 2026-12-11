"""Golden scenario 31: every computer sold in the shop opens its desktop from the item panel."""

KINDS = ["laptop_thin", "laptop_rugged", "pc_mini_monitor", "pc_all_in_one", "touchscreen_wall", "tablet_arm", "sbc_screen"]


def run(w) -> None:
    w.order(KINDS)
    w.open_parcels()
    for kind in KINDS:
        item = w.item(kind)
        w.select(item)
        w.page.click("[data-testid=item-use]")
        w.page.wait_for_selector("[data-testid=computer-close]", timeout=120000)
        w.check(w.page.is_visible("[data-testid=icon-browser]") or w.page.is_visible("[data-testid=task-browser]"),
                f"{kind} opens a desktop with the shop")
        w.close_computer()
    w.screenshot("computers")
