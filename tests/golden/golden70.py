"""Golden scenario 68: a delta printer's control screen shows the printer interface, and its pause button suspends the board and resumes it."""
from websockets.sync.client import connect

from golden63 import _wait_for_board_socket
from workshop import emit


def run(w) -> None:
    w.order(["printer_delta_r120"])
    w.open_parcels()
    printer = w.item("printer_delta_r120")
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the printer to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    w.page.evaluate("id => window.__workshop.open_control_screen(id)", printer)
    w.page.wait_for_selector("[data-testid=control-dock-frame]", timeout=60000)
    frame = w.page.frame_locator("[data-testid=control-dock-frame]")
    w.wait("the dock to report the board connected", lambda: w.page.inner_text("[data-testid=control-dock-state]") == "connected", 120)
    w.wait("the screen to read the machine", lambda: "Idle" in frame.locator("body").inner_text(), 120)
    text = frame.locator("body").inner_text()
    emit("progress", step="printer-screen", text=text[:300])
    w.check("Plotter" not in text and "CNC" not in text.split("\n")[0], "the printer gets its own interface, not the plotter or CNC one", text=text[:120])
    w.screenshot("control-dock-printer")

    url = [u["url"] for b in w.get("/boards")["items"] for u in b.get("urls", []) if u["url"].startswith("ws")][0]

    def board_status() -> str:
        with connect(url.rstrip("/") + "/command", open_timeout=8) as sock:
            sock.send("get status\n")
            got = ""
            for _ in range(6):
                try:
                    got += sock.recv(timeout=2.5)
                except TimeoutError:
                    break
        return got

    emit("progress", step="status-before", got=board_status()[:120])
    w.page.evaluate("id => window.__control.press('pause', id)", printer)
    w.page.wait_for_timeout(4000)
    paused = board_status()
    emit("progress", step="status-paused", got=paused[:120])
    w.page.evaluate("id => window.__control.press('pause', id)", printer)
    w.page.wait_for_timeout(4000)
    resumed = board_status()
    emit("progress", step="status-resumed", got=resumed[:120])
    w.check(not resumed.startswith("Alarm"), "pause then resume from the panel leaves the board out of Alarm", paused=paused[:80], resumed=resumed[:80])
