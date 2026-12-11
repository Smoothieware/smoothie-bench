"""Golden scenario 32: pausing the simulation makes the control app say why nothing moves, and resuming clears it."""
import json
import urllib.request


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    mill = w.item("mill_desktop_3axis")
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.connect_control()

    def playback(paused: bool) -> None:
        request = urllib.request.Request(f"{w.api_url}/sessions/{w.session()}/playback", data=json.dumps({"is_paused": paused, "speed": None}).encode(),
                                         method="POST", headers={"content-type": "application/json"})
        urllib.request.urlopen(request).close()

    held = "[data-testid=control-held]"
    playback(True)
    w.wait("the held message", lambda: w.page.locator(held).count() == 1 and "paused" in w.page.inner_text(held), 120)
    w.screenshot("held")
    playback(False)
    w.wait("the message to clear", lambda: w.page.locator(held).count() == 0, 120)
    w.check(True, "resuming clears the held message")
