"""Golden scenario 11: the computer's camera viewer shows a live render of a running pick and place machine."""

import urllib.error
import urllib.parse
import urllib.request

from playwright.sync_api import TimeoutError
from workshop import emit

RENDER = "software"


def run(w) -> None:
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(["pick_place_scara"])
    w.open_parcels()
    machine = w.item("pick_place_scara")
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the pick and place to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.computer("camera")
    app = w.page.locator("[data-testid=camera-app]")
    app.locator("summary").click(timeout=300_000)
    link = app.locator("a:has-text('Download PNG')").get_attribute("href")
    address = urllib.parse.urljoin(w.ui_url, link)

    def snapshot():
        try:
            with urllib.request.urlopen(address, timeout=300) as answer:
                data = answer.read()
                return data if data[:4] == b"\x89PNG" else None
        except urllib.error.HTTPError as error:
            emit("warning", status=error.code, body=error.read()[:300].decode(errors="replace"))
        except OSError as error:
            emit("warning", error=str(error))
        w.page.wait_for_timeout(10_000)
        return None

    data = w.wait("a camera picture over the API", snapshot, 900)
    w.check(len(data) > 1000, "the camera endpoint renders a PNG of the running machine", bytes=len(data))
    shown = "() => { const image = document.querySelector('[data-testid=camera-app] img'); return image !== null && image.naturalWidth > 0; }"
    # A busy renderer can refuse a stream; the viewer then says so and offers the button again.
    for _ in range(20):
        if app.locator("button:has-text('Start preview')").count():
            app.locator("button:has-text('Start preview')").click()
        try:
            w.page.wait_for_function(shown, timeout=60_000)
            break
        except TimeoutError:
            emit("warning", note="preview not shown yet", text=app.inner_text()[-300:])
    w.page.wait_for_function(shown, timeout=60_000)
    w.page.wait_for_timeout(3000)
    w.screenshot("camera-app")
    w.check(True, "the camera viewer shows a render of the running machine")
