"""Golden scenario 27: the 3D room comes back after the graphics context is lost."""


def run(w) -> None:
    w.page.wait_for_timeout(3000)
    canvas = w.page.locator("[data-testid=workshop-canvas]")
    before = len(canvas.screenshot())
    w.page.evaluate("""() => {
        const gl = document.querySelector('[data-testid=workshop-canvas]').getContext('webgl2');
        window.__lose = gl.getExtension('WEBGL_lose_context');
        window.__lose.loseContext();
    }""")
    w.wait("the lost-view message", lambda: "3D view was lost" in w.page.inner_text("[data-testid=workshop-page]"), 120)
    w.check(True, "a lost view is explained")
    w.screenshot("lost")
    w.page.evaluate("() => window.__lose.restoreContext()")
    w.wait("the message to leave", lambda: "3D view was lost" not in w.page.inner_text("[data-testid=workshop-page]"), 120)
    w.page.wait_for_timeout(5000)
    after = len(canvas.screenshot())
    # A blank canvas compresses to almost nothing; the restored room is about as detailed as before.
    w.check(after > before * 0.7, "the room is drawn again", before_bytes=before, after_bytes=after)
    w.screenshot("restored")
    w.check(not w.errors, "no console errors", errors=w.errors[:3])
