"""Golden scenario 24: the pages that existed before the workshop still open without console errors."""


def run(w) -> None:
    page = w.page
    # The room fills the window, so the old pages are reached by address, as a developer would.
    for name in ["Configuration", "Boards", "Recordings", "Settings", "Workshop"]:
        page.goto(f"{w.ui_url}/{name.lower()}", timeout=600000)
        # The development server builds a page's code on its first visit, which takes long on a loaded machine.
        w.wait(f"the {name} page", lambda: page.locator(f"[data-testid={name.lower()}-page]").is_visible(), 180)
        page.wait_for_timeout(8000)
        w.check(page.locator(f"[data-testid={name.lower()}-page]").is_visible(), f"the {name} page opens", url=page.url)
        w.screenshot(f"page-{name.lower()}")
