"""Golden scenario 91: workshop polish row 8, graphics-context loss with an open draft: losing the 3D context shows an explanation and the
rebuild offer, an unfinished rename survives, restoring the context clears the notice, and the room draws again."""


def run(w) -> None:
    page = w.page
    page.wait_for_timeout(3000)
    laptop = next(i for i, v in w.items().items() if v["catalogue_id"] == "laptop")
    w.select(laptop)
    page.fill("[data-testid=item-rename]", "Unfinished name")
    lose = "() => { const c = document.querySelector('[data-testid=workshop-canvas]') || document.querySelector('canvas'); const e = c.getContext('webgl2') || c.getContext('webgl'); const x = e.getExtension('WEBGL_lose_context'); window.__x = x; x.loseContext(); return !!x; }"
    w.check(page.evaluate(lose) is True, "the graphics context was lost on purpose")
    page.wait_for_timeout(500)
    w.check(page.locator("text=The 3D view was interrupted").count() > 0, "the page explains that the 3D view was interrupted")
    page.wait_for_selector("[data-testid=workshop-rebuild-view]", timeout=8000)
    count = page.locator("[data-testid=item-rename]").count()
    value = page.locator("[data-testid=item-rename]").input_value() if count else None
    w.check(value == "Unfinished name", "the unfinished rename survives the loss", fields=count, value=value)
    page.evaluate("() => window.__x.restoreContext()")
    page.wait_for_timeout(2500)
    w.check(page.locator("text=The 3D view was interrupted").count() == 0, "the notice clears after the context returns")
    w.check(page.locator("[data-testid=workshop-rebuild-view]").count() == 0, "the rebuild offer goes away after the context returns")
    w.check(page.locator("[data-testid=item-rename]").input_value() == "Unfinished name", "the unfinished rename survives the restore")
    w.screenshot("context-restored")
