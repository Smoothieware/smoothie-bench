"""Camera capture and interrupted preference flush in an isolated workshop."""
import base64
import math


def run(w):
    page = w.page
    failures = []
    page.on("response", lambda r: failures.append([r.status, r.url]) if r.status >= 400 else None)
    camera = lambda: page.evaluate("() => window.__workshop.camera()")
    page.click("[data-testid=workshop-add-right]")
    w.wait("second bench", lambda: len(w.get("/workshops/default")["slots"]) == 2)
    entry = next(e["id"] for e in w.catalogue if e["id"].startswith("mill_desktop_3axis") and e["for_sale"])
    w.order([entry])
    w.open_parcels()
    mill = w.item(entry)

    def visit():
        w.select(mill)
        page.click("[data-testid=item-machine-view]", timeout=10000)
        page.wait_for_function("() => window.__workshop.camera().ready", timeout=15000)
        page.wait_for_timeout(900)

    visit()
    w.check(camera()["item"] == mill, "visit unpowered mill")
    w.check(not page.locator('button[aria-label^="Next machine "]').count(), "single machine hides chevrons")
    page.keyboard.press("f")
    w.check(camera()["mode"] == "free", "no tracking without live position")
    for _ in range(20):
        page.keyboard.press("j")
    page.wait_for_timeout(400)
    rear = camera()
    page.wait_for_timeout(400)
    w.check(camera()["hidden"] == rear["hidden"] and camera()["faded"] == rear["faded"], "steady rear obstruction state", camera=rear)
    # Dispatch the actual photo command in the exit task before another animation frame.
    photos = page.evaluate("""() => {
        const save = HTMLAnchorElement.prototype.click;
        const captures = [];
        HTMLAnchorElement.prototype.click = function () { captures.push(this.href); };
        const photo = () => document.querySelector('[data-testid=hud-photo]').click();
        try {
            photo();
            document.querySelector('[data-testid=machine-view-leave]').click();
            photo();
            return captures;
        } finally { HTMLAnchorElement.prototype.click = save; }
    }""")
    w.check(len(photos) == 2 and photos[0] != photos[1], "two independent photo passes")
    for name, image in zip(["rear", "exit"], photos):
        assert image.startswith("data:image/png;base64,")
        (w.folder / (name + "-photo.png")).write_bytes(base64.b64decode(image.split(",", 1)[1]))
    end = camera()
    w.check(not end["targets"] and not end["ghosts"] and not end["hidden"], "immediate photo restores presentation", camera=end)
    page.wait_for_timeout(850)
    visit()
    # Synthetic visibility event on the real canvas, in the wheel task, before the 250 ms debounce.
    saved = page.evaluate("""() => {
        const canvas = document.querySelector('[data-testid=workshop-canvas]');
        const rect = canvas.getBoundingClientRect();
        canvas.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, deltaY: -120,
            clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2 }));
        const adjusted = window.__workshop.camera();
        Object.defineProperty(document, 'hidden', { value: true, configurable: true });
        document.dispatchEvent(new Event('visibilitychange'));
        document.querySelector('[data-testid=machine-view-leave]').click();
        delete document.hidden;
        document.dispatchEvent(new Event('visibilitychange'));
        return { adjusted, end: window.__workshop.camera() };
    }""")
    w.check(not saved["end"]["targets"], "leave during simulated tab hide")
    page.wait_for_timeout(550)
    page.reload()
    page.wait_for_function("() => !!window.__workshop?.camera")
    page.wait_for_timeout(1500)
    visit()
    loaded = camera()
    w.check(not math.isclose(loaded["ratio"], rear["ratio"]) and math.isclose(loaded["ratio"], saved["adjusted"]["ratio"], rel_tol=1e-6)
            and math.dist(loaded["direction"], rear["direction"]) < 0.001,
            "hidden wheel change persisted", camera=loaded)
    page.keyboard.press("Home")
    page.keyboard.press("Escape")
    page.wait_for_timeout(800)
    w.check(not failures, "network requests completed", failures=failures)
