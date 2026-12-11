"""Golden scenario 56: the browser's Help bookmark and Reload button."""


def run(w) -> None:
    page = w.page
    w.computer("browser")
    page.click("[data-testid=bookmark-help]")
    w.wait("the help page", lambda: page.locator("[data-testid=shop-help]").count() == 1, 120)
    w.check(page.input_value("[data-testid=browser-address]") == "robosprout.shop/help", "the address bar follows the bookmark")
    page.click("[data-testid=browser-reload]")
    page.wait_for_timeout(3000)
    w.check(page.locator("[data-testid=shop-help]").count() == 1, "reload keeps the page")
    w.screenshot("help")
