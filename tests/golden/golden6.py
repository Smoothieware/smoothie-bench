"""Golden scenario 6: two machines, two computers and one pendant moved between them while an outside
program stays connected to the first board."""

from websockets.sync.client import connect


def ask(outside, line: str) -> str:
    """Sends a line as host software would and returns everything up to its ok."""
    outside.send(line + "\n")
    said = ""
    for _ in range(40):
        said += str(outside.recv(timeout=60))
        if "ok" in said:
            return said
    raise AssertionError(f"no ok for {line}: {said!r}")


def run(w) -> None:
    mini = next(e["id"] for e in w.catalogue if e["name"] == "Mini PC with monitor")
    pendant = next(e["id"] for e in w.catalogue if e["name"].startswith("Wired pendant"))
    wanted = ["plotter_corexy_400", "pick_place_scara", mini, pendant]
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    # Two machines and a second computer need more than two benches.
    w.page.click("[data-testid=workshop-add-right]")
    w.page.wait_for_timeout(1500)
    w.order(wanted)
    w.open_parcels()
    first, second, second_pc, hand = (w.item(i) for i in wanted)
    laptop = w.item("laptop")

    def board_of(machine: str) -> dict:
        board_id = w.items()[machine]["kind"]["machine"]["board_ids"][0]
        return next(b for b in w.get("/boards")["items"] if b["definition"]["board_id"] == board_id)

    def tip(machine: str) -> list:
        return w.get(f"/sessions/{board_of(machine)['session_id']}/state")["machine"]["tool"]["tip_mm"]

    for machine in (first, second):
        w.select(machine)
        w.page.click("[data-testid=item-power]")
        w.wait("a machine to run", lambda: board_of(machine).get("session_id"), 600)
        w.page.wait_for_timeout(5000)
    port = next(r["host_port"] for r in board_of(first)["status"]["ports"]["redirects"] if r["name"] == "ws")
    outside = connect(f"ws://127.0.0.1:{port}/command", open_timeout=300, ping_interval=None)
    w.check("ok" in ask(outside, "M114"), "an outside program talks to the first board", port=port)

    for computer, machine in ((laptop, first), (second_pc, second)):
        w.select(computer)
        w.page.select_option("[data-testid=item-link]", machine)
        w.page.wait_for_timeout(1500)
    w.wait('both boards to be running', lambda: all(b['status']['state'] == 'running' for b in w.get('/boards')['items']), 240)
    for computer, machine in ((laptop, first), (second_pc, second), (laptop, first)):
        w.page.evaluate("id => window.__workshop.open_computer(id)", computer)
        w.page.wait_for_timeout(800)
        icon = w.page.locator("[data-testid=icon-control]")
        w.page.click(f"[data-testid={'icon' if icon.is_visible() else 'task'}-control]")
        name = board_of(machine)["definition"]["board_id"]
        said = w.wait("the computer to connect to its own machine", lambda: (t := w.page.inner_text("[data-testid=computer]")) and f"Pinned · {name}" in t and "connected" in t and "disconnected" not in t and t, 300)
        w.check(f"Pinned · {name}" in said, "each computer drives the machine it is pinned to", computer=computer, board=name)
        w.close_computer()

    for machine, other in ((first, second), (second, first)):
        w.select(hand)
        w.page.select_option("[data-testid=item-link]", machine)
        # No pause: the pendant has to wait for the new link itself, or it moves the machine linked before.
        w.page.click("[data-testid=item-use-pendant]")
        w.wait("the pendant to connect", lambda: w.page.inner_text("[data-testid=pendant-state]") == "connected" and "X " in w.page.inner_text("[data-testid=pendant-display]"), 300)
        moved_from, still_at = tip(machine), tip(other)
        w.page.click("[data-testid=pendant-step-10]")
        w.page.focus("[data-testid=pendant-wheel]")
        for _ in range(3):
            w.page.keyboard.press("ArrowRight")
            w.page.wait_for_timeout(1500)
        now = w.wait("the wheel to move its machine", lambda: (t := tip(machine)) and abs(t[0] - moved_from[0] - 30) < 0.5 and t, 600)
        w.check(max(abs(a - b) for a, b in zip(tip(other), still_at)) < 0.01, "the pendant moved only its own machine", moved=[moved_from, now], other=still_at)
        w.screenshot(f"pendant-{machine}")
        w.page.keyboard.press("Escape")
        w.page.wait_for_timeout(800)
        w.check("ok" in ask(outside, "M114"), "the outside program is still connected", machine=machine)
    # The pendant is also reachable from the machine view of the machine it controls.
    watched = w.get(f"/sessions/{board_of(second)['session_id']}/state")["machine"]["tool"]["tip_mm"]
    w.select(second)
    w.page.click("[data-testid=item-simulation]")
    w.page.click("[data-testid=machine-pendant-open]")
    w.wait("the pendant to connect over the machine view", lambda: w.page.inner_text("[data-testid=pendant-state]") == "connected", 300)
    w.page.click("[data-testid=pendant-step-10]")
    w.page.focus("[data-testid=pendant-wheel]")
    w.page.keyboard.press("ArrowRight")
    moved = w.wait("the wheel to move the watched machine", lambda: (t := tip(second)) and abs(t[0] - watched[0] - 10) < 0.5 and t, 600)
    w.check(True, "the pendant works beside the machine view", moved=[watched, moved])
    w.screenshot("pendant-machine-view")
    w.page.keyboard.press("Escape")
    outside.close()
