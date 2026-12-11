"""Golden scenario 41: Escape closes one thing at a time: help, inventory, the computer, then the selection."""


def run(w) -> None:
    page = w.page
    page.wait_for_selector("[data-testid=workshop-page]", timeout=300_000)
    page.wait_for_timeout(3000)

    def press(key: str) -> None:
        page.keyboard.press(key)
        page.wait_for_timeout(800)

    def shown(testid: str) -> bool:
        return page.locator(f"[data-testid={testid}]").count() > 0

    page.focus("[data-testid=workshop-page]")
    press("n")
    w.check(shown("workshop-item-panel"), "N selects an item")
    press("?")
    press("i")
    w.check(shown("workshop-help") and shown("workshop-inventory"), "help and inventory are both open")
    press("Escape")
    w.check(not shown("workshop-inventory") and shown("workshop-help"), "first Escape closes the inventory only")
    press("Escape")
    w.check(not shown("workshop-help") and shown("workshop-item-panel"), "second Escape closes the help only")
    press("Escape")
    w.check(not shown("workshop-item-panel"), "third Escape drops the selection")
    w.computer("notes")
    press("Escape")
    w.check(not shown("computer-close"), "Escape leaves the computer")
    for key in ("1", "2", "3"):
        page.focus("[data-testid=workshop-page]")
        press(key)
        press("Escape")
    w.screenshot("after-escapes")
    w.check(shown("workshop-page"), "Escape from each bench level returns without errors")
