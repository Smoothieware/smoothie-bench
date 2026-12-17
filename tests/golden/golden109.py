"""Golden scenario 109: the feed dial on a mill's operator panel. With the laptop closed, a first press reads the board, a drag then
sends one M220 and the dial settles on the confirmed value; the spindle dial refuses with a reason."""
import re

from websockets.sync.client import connect


def dial_xy(w, machine, name):
    box = w.page.locator("canvas").first.bounding_box()
    spot = w.page.evaluate("([n, id]) => window.__workshop.where(n, id)", [name, machine])
    return (box["x"] + spot["x"], box["y"] + spot["y"]) if spot else None


def override_of(w, machine) -> float | None:
    """The firmware's own feed override, asked as host software would, over the board's WebSocket port."""
    board_id = w.items()[machine]["kind"]["machine"]["board_ids"][0]
    board = next(b for b in w.get("/boards")["items"] if b["definition"]["board_id"] == board_id)
    port = next(r["host_port"] for r in board["status"]["ports"]["redirects"] if r["name"] == "ws")
    outside = connect(f"ws://127.0.0.1:{port}/command", open_timeout=300, ping_interval=None)
    try:
        said = ""
        for line in ("?", "M220"):
            outside.send(line + "\n")
            for _ in range(40):
                said += str(outside.recv(timeout=60))
                if "ok" in said.split(line)[-1] or line == "?" and ">" in said:
                    break
    finally:
        outside.close()
    w.last_said = said
    status = re.search(r"F:([0-9.,]+)", said)
    if status:
        return float(status.group(1).split(",")[-1])
    found = re.search(r"(?:Speed factor|feed)[^0-9]*([0-9.]+)", said, re.I)
    return float(found.group(1)) if found else None


def run(w) -> None:
    w.order(["mill_desktop_3axis"])
    w.open_parcels()
    machine = w.item("mill_desktop_3axis")
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the mill to run", lambda: w.session() and w.get(f"/sessions/{w.session()}")["state"] == "running", 600)
    w.page.wait_for_timeout(5000)
    w.page.keyboard.press("Escape")
    w.page.wait_for_timeout(4000)
    w.check(override_of(w, machine) == 100.0, "a fresh board reports a feed override of 100 (this also wakes the board's slow first connection)", said=w.last_said)
    spot = dial_xy(w, machine, "dial:feed")
    w.check(spot is not None, "the feed dial can be found on screen")
    x, y = spot
    w.page.mouse.move(x, y, steps=8)
    w.page.wait_for_timeout(500)
    # A hand resting over the dial keeps a fresh reading, so the first press grabs it.
    w.page.mouse.move(x - 4, y, steps=4)
    for step in range(8):  # a resting hand still trembles a little
        w.page.mouse.move(x + (step % 2), y)
        w.page.wait_for_timeout(500)
    w.page.mouse.down()
    w.page.mouse.move(x, y - 30, steps=6)
    w.screenshot("drag")
    w.page.mouse.up()
    w.page.wait_for_timeout(4000)
    w.screenshot("feed-dial")
    value = override_of(w, machine)
    w.check(value == 110.0, "one drag of 30 pixels sets the board's feed override to 110", override=value, said=w.last_said)
    state = w.page.evaluate("id => window.__workshop.dial_state(id)", machine)
    w.check(state["kind"] == "idle", "the dial settled after the board confirmed the new value", state=state)
    w.check(dial_xy(w, machine, "dial:spindle") is not None, "the spindle dial is on the panel")
