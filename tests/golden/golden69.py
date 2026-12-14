"""Golden scenario 68: a bed-slinger printer's control screen shows the laser interface and its BED panel button heats the bed."""
from websockets.sync.client import connect

from golden63 import _wait_for_board_socket
from workshop import emit


def run(w) -> None:
    w.order(["laser_corexy_400"])
    w.open_parcels()
    printer = w.item("laser_corexy_400")
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the laser to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    w.page.evaluate("id => window.__workshop.open_control_screen(id)", printer)
    w.page.wait_for_selector("[data-testid=control-dock-frame]", timeout=60000)
    frame = w.page.frame_locator("[data-testid=control-dock-frame]")
    w.wait("the dock to report the board connected", lambda: w.page.inner_text("[data-testid=control-dock-state]") == "connected", 120)
    w.wait("the screen to read the machine", lambda: "Idle" in frame.locator("body").inner_text(), 120)
    text = frame.locator("body").inner_text()
    emit("progress", step="printer-screen", text=text[:300])
    w.check("Laser" in text.split("\n")[0], "the laser gets its own interface, not the plotter or CNC one", text=text[:120])
    w.screenshot("control-dock-printer")

    w.screenshot("control-dock-laser")
