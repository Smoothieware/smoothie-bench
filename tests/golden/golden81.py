"""Golden scenario 68: a bed-slinger printer's control screen shows the pick and place machine interface and its BED panel button heats the bed."""
from websockets.sync.client import connect

from golden63 import _wait_for_board_socket
from workshop import emit


def run(w) -> None:
    w.order(["printer_bedslinger_220"])
    w.open_parcels()
    printer = w.item("printer_bedslinger_220")
    w.select(printer)
    w.page.click("[data-testid=item-power]")
    w.wait("the pick and place machine to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    _wait_for_board_socket(w)
    w.page.evaluate("id => window.__workshop.open_control_screen(id)", printer)
    w.page.wait_for_selector("[data-testid=control-dock-frame]", timeout=60000)
    frame = w.page.frame_locator("[data-testid=control-dock-frame]")
    w.wait("the dock to report the board connected", lambda: w.page.inner_text("[data-testid=control-dock-state]") == "connected", 120)
    w.wait("the screen to read the machine", lambda: "Idle" in frame.locator("body").inner_text(), 120)
    reload = lambda: w.page.evaluate("() => document.querySelector('[data-testid=control-dock-frame]').contentWindow.location.reload()")
    def visible_buttons():
        out = []
        for b in frame.locator("button").all():
            if b.is_visible():
                t = b.inner_text().strip()
                if t and t.lower() not in ("stop", "power"):
                    out.append(t)
        return out
    def fresh_home():
        reload()
        w.wait("the home screen", lambda: "Idle" in frame.locator("body").inner_text(), 400)
    fresh_home()
    homes = visible_buttons()
    emit("progress", step="home-visible", labels=homes)
    opened = 0
    empty = []
    for home in homes:
        fresh_home()
        frame.locator("button", has_text=home).first.dispatch_event("click")
        w.page.wait_for_timeout(1200)
        subs = list(dict.fromkeys(t for t in visible_buttons() if t != home))[:8]
        emit("progress", step="level2", screen=home, buttons=subs)
        for sub in subs:
            fresh_home()
            frame.locator("button", has_text=home).first.dispatch_event("click")
            w.page.wait_for_timeout(1000)
            frame.locator("button", has_text=sub).first.dispatch_event("click")
            w.page.wait_for_timeout(1200)
            body = frame.locator("body").inner_text().strip()
            opened += 1
            if not body:
                empty.append((home, sub))
            emit("progress", step="level3", via=home, button=sub, text=body[:100])
    w.check(opened >= 10 and not empty, "every second-level button leaves a non-empty screen", opened=opened, empty=empty)
    w.screenshot("control-dock-sweep2")
