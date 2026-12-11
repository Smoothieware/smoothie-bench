"""Golden scenario 24: the pages that existed before the workshop still open without console errors."""


def run(w) -> None:
    page = w.page
    for name in ["Simulation", "Configuration", "Boards", "Recordings", "Settings", "Workshop"]:
        page.click(f"header >> text={name}", timeout=60000)
        # The development server builds a page's code on its first visit, which takes long on a loaded machine.
        w.wait(f"the {name} page", lambda: page.locator(f"[data-testid={name.lower()}-page]").is_visible(), 180)
        page.wait_for_timeout(8000)
        w.check(page.locator(f"[data-testid={name.lower()}-page]").is_visible(), f"the {name} page opens", url=page.url)
        w.screenshot(f"page-{name.lower()}")
