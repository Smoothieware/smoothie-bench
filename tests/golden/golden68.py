"""Golden scenario 68: a bed-slinger printer's control screen shows the printer interface and its BED panel button heats the bed."""
from websockets.sync.client import connect

from golden63 import _wait_for_board_socket
from workshop import emit


def run(w) -> None:
    w.order(["printer_bedslinger_220"])
    w.open_parcels()
    printer = w.item("printer_bedslinger_220")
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

    boards = w.get("/boards")
    url = [u["url"] for b in boards["items"] for u in b.get("urls", []) if u["url"].startswith("ws")][0]
    w.page.evaluate("id => window.__control.press('bed', id)", printer)
    w.page.wait_for_timeout(5000)
    with connect(url.rstrip("/") + "/command", open_timeout=8) as sock:
        sock.send("M105\n")
        got = ""
        for _ in range(6):
            try:
                got += sock.recv(timeout=2.5)
            except TimeoutError:
                break
    emit("progress", step="m105", got=got[:300])
    w.check("/60" in got, "the BED panel button set the bed target to 60 on the board", answer=got[:200])
    w.wait("the printer screen to show the temperatures", lambda: "Unknown" not in frame.locator("body").inner_text(), 120)
    emit("progress", step="temps", text=frame.locator("body").inner_text()[:300])
    import re
    bed = lambda: float(re.search(r"Build plate\n([0-9.]+)", frame.locator("body").inner_text()).group(1))
    w.wait("the screen to show the bed warming above room temperature", lambda: bed() > 26, 300)
    w.check(True, "the screen shows the heating bed live", bed_c=bed())
    w.screenshot("control-dock-printer-heating")
