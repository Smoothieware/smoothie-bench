"""Golden scenario 43: the pages that existed before the workshop still open without console or page errors."""


def run(w) -> None:
    page = w.page
    page.wait_for_selector("[data-testid=workshop-page]", timeout=300_000)
    root = page.url.split("/workshop")[0].rstrip("/")
    for path in ("/simulation", "/configuration", "/boards", "/recordings", "/settings"):
        page.goto(root + path)
        page.wait_for_function("() => document.body.innerText.length > 80", timeout=300_000)
        page.wait_for_timeout(5000)
        w.check(path in page.url, "the page opens", path=path, url=page.url)
        w.screenshot(path.strip("/"))
