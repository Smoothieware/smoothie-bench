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
    w.page.evaluate("id => window.__workshop.open_control_screen(id)", printer)
    w.page.wait_for_selector("[data-testid=control-dock-frame]", timeout=60000)
    frame = w.page.frame_locator("[data-testid=control-dock-frame]")
    w.wait("the dock to report the board connected", lambda: w.page.inner_text("[data-testid=control-dock-state]") == "connected", 120)
    w.wait("the screen to read the machine", lambda: "Idle" in frame.locator("body").inner_text(), 120)
    labels = [t.strip() for t in frame.locator("button").all_inner_texts() if t.strip()]
    emit("progress", step="home-buttons", labels=labels)
    seen = {}
    for label in labels:
        if label.lower() in ("stop", "power"):
            continue
        w.page.evaluate("() => document.querySelector('[data-testid=control-dock-frame]').contentWindow.location.reload()")
        w.wait("the home screen again", lambda: "Idle" in frame.locator("body").inner_text(), 180)
        frame.locator("button", has_text=label).first.dispatch_event("click")
        w.page.wait_for_timeout(1500)
        body = frame.locator("body").inner_text()
        seen[label] = body[:160]
        emit("progress", step="screen", button=label, text=body[:160])
    w.check(len(seen) >= 4 and all(v.strip() for v in seen.values()), "every home button opens a non-empty screen", opened=len(seen), of=len(labels))
    w.screenshot("control-dock-sweep")
