"""Golden scenario 63: the control screen of a powered A3 plotter opens beside it and runs smoothie-control against the board.

The embedded smoothie-control app must connect to the board's WebSocket, read its position, and a jog pressed on the
screen must move the machine (the board then reports the new position back to the screen).
"""
import time

from websockets.sync.client import connect

from workshop import emit


def _wait_for_board_socket(w, seconds: int = 240) -> None:
    """The board's network comes up well after the session reports running: wait until its WebSocket console answers."""
    boards = w.get("/boards")
    urls = [u["url"] for b in (boards if isinstance(boards, list) else boards.get("items", [])) for u in b.get("urls", []) if u["url"].startswith("ws")]
    started = time.time()
    while True:
        try:
            with connect(urls[0].rstrip("/") + "/command", open_timeout=8) as sock:
                sock.send("version\n")
                sock.recv(timeout=4)
            return
        except Exception:
            if time.time() - started > seconds:
                raise
            time.sleep(3)


def run(w) -> None:
    w.order(["plotter_a3"])
    w.open_parcels()
    plotter = w.item("plotter_a3")
    w.select(plotter)
    w.page.click("[data-testid=item-power]")
    w.wait("the plotter to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    w.page.evaluate("id => window.__workshop.open_control_screen(id)", plotter)
    w.page.wait_for_selector("[data-testid=control-dock-frame]", timeout=60000)
    w.check(w.page.locator("[data-testid=control-dock-missing]").count() == 0, "the control app is staged")
    frame = w.page.frame_locator("[data-testid=control-dock-frame]")
    w.wait("the dock to report the board connected", lambda: w.page.inner_text("[data-testid=control-dock-state]") == "connected", 120)
    w.wait("the screen to read the position", lambda: "0 mm" in frame.locator("body").inner_text(), 120)
    w.screenshot("control-dock")
    frame.get_by_text("Move", exact=True).first.click()
    w.page.wait_for_timeout(2000)
    frame.get_by_text("Jog X", exact=True).first.click()
    w.page.wait_for_timeout(2000)
    tip = lambda: w.get(f"/sessions/{w.session()}/state")["machine"]["tool"]["tip_mm"]
    before = tip()
    frame.get_by_role("button", name="+10 mm").click()
    title = lambda: frame.locator("body").inner_text().split("\n")[0]
    w.wait("the board to report X moved by 10 mm", lambda: "Jog X" in title() and "10 mm" in title(), 90)
    w.check(True, "a jog from the embedded control screen moved the machine", title=title())
    w.wait("the simulated machine to arrive 10 mm further in X", lambda: abs((tip()[0] - before[0]) - 10) < 0.5, 300)
    after = tip()
    w.check(abs(after[1] - before[1]) < 0.1, "only X moved in the machine model", before=before, after=after)
    w.screenshot("control-dock-moved")
    frame.get_by_role("button", name="Home X").click()
    w.wait("the Reference axes screen", lambda: "Reference axes" in title(), 30)
    frame.get_by_role("button", name="Home X").click()
    w.wait("Home X from the embedded screen to drive X toward its endstop", lambda: tip()[0] < after[0] - 1, 600)
    settled = w.steady("the homed position to stop changing", lambda: tip()[0], 15)
    w.check(abs(tip()[1] - before[1]) < 0.1, "Home X from the embedded control screen moved only X", homed_x=settled)
    w.screenshot("control-dock-homed")
    # Panel buttons: a button without a function says so, the pause button reaches the board.
    w.page.evaluate("id => window.__control.press('vacuum', id)", plotter)
    w.wait("the vacuum button to explain itself", lambda: "no function" in w.page.inner_text("[data-testid=control-dock-notice]"), 30)
    w.page.evaluate("id => window.__control.press('pause', id)", plotter)
    w.wait("the pause button to be accepted", lambda: w.page.locator("[data-testid=control-dock-notice]").count() == 0, 30)
    w.page.wait_for_timeout(4000)
    w.page.evaluate("id => window.__control.press('pause', id)", plotter)
    w.page.wait_for_timeout(4000)
    w.check(w.page.locator("[data-testid=control-dock-notice]").count() == 0, "pause and resume buttons reached the board without error")
    w.screenshot("control-dock-buttons")
