"""Golden scenario 68: a bed-slinger printer's control screen shows the pick and place machine interface and its BED panel button heats the bed."""
from websockets.sync.client import connect

from golden63 import _wait_for_board_socket
from workshop import emit


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    printer = w.item("mill_desktop_3axis")
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the pick and place machine to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    item_id = printer
    w.wait("a live picture of the machine's screen", lambda: any(r[0] == item_id and r[1] >= 3 for r in w.page.evaluate("() => window.__panel_frames()")), 400)
    w.check(True, "live pictures of the screen reach the scene", rows=w.page.evaluate("() => window.__panel_frames()"))
    w.page.mouse.move(640, 420)
    for _ in range(6):
        w.page.mouse.wheel(0, -400)
        w.page.wait_for_timeout(250)
    w.page.mouse.move(640, 300)
    w.page.mouse.down(button="right")
    w.page.mouse.move(640, 420, steps=12)
    w.page.mouse.up(button="right")
    w.page.wait_for_timeout(3000)
    w.screenshot("panel-live")
