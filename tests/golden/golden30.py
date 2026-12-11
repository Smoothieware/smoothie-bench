"""Golden scenario 30: a webcam on a stand shows a rendered view of the running mill next to it."""
import urllib.error
import urllib.parse
import urllib.request

RENDER = "software"
SHOWN = "() => { const i = document.querySelector('[data-testid=webcam-image]'); return !!i && i.complete && i.naturalWidth === 480; }"
SETTLED = ("() => !!document.querySelector('[data-testid=webcam-note]')"
           " || (document.querySelector('[data-testid=webcam-image]')?.naturalWidth ?? 0) > 0")


def run(w) -> None:
    wanted = ["mill_desktop_3axis", "webcam_stand"]
    w.order(wanted)
    w.open_parcels()
    mill, webcam = (w.item(i) for i in wanted)
    w.select(mill)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.select(webcam)
    w.page.wait_for_function(SETTLED, timeout=600000)
    if not w.page.evaluate(SHOWN):
        address = urllib.parse.urljoin(w.api_url, w.page.get_attribute("[data-testid=webcam-image]", "src"))
        try:
            urllib.request.urlopen(address)
        except urllib.error.HTTPError as refused:
            raise AssertionError(f"{refused.code} {refused.read()[:500]} for {address}") from refused
        raise AssertionError(f"the address answers but the page did not show it: {address}")
    w.check(True, "the webcam shows a rendered picture")
    w.screenshot("webcam")
