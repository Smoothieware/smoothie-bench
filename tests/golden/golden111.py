"""Golden scenario 111: two laptops keep their own desktops over a reload without sending anything; the machine monitor follows three machines
(running, paused, off) with no request of its own; the console survives a restart of the board; outside software uses the copied
address; closing the lid ends a held jog."""
import json
import re
import urllib.error
import urllib.request

from websockets.sync.client import connect

from laptop_steps import Traffic, board_of, open_laptop, reload, switch_on, to_front, windows
from workshop import emit

LONG_JOB = "G91\n" + "G1 X20 F120\nG1 X-20 F120\n" * 20 + "G90\n"


def _developer(w, is_on: bool) -> None:
    w.page.goto(w.ui_url + "/settings")
    box = w.page.locator("[data-testid=ui-preferences] label", has_text=re.compile("developer", re.I)).locator("input").first
    box.wait_for()
    w.page.wait_for_timeout(1000)
    box.set_checked(is_on)
    w.page.wait_for_timeout(1000)
    w.page.goto(w.ui_url + "/workshop")
    w.page.wait_for_timeout(4000)


def _same(left: list, right: list) -> bool:
    plain = lambda rows: sorted((r["id"], r["shown"], r["max"], r["front"], tuple(r["box"]) if r["shown"] else None) for r in rows)
    order = lambda rows: [r["id"] for r in sorted(rows, key=lambda r: r["z"])]
    return plain(left) == plain(right) and order(left) == order(right)


def http_status(url: str) -> int:
    """The board's answer; without a page on its card it is 404, which still comes from the board."""
    try:
        return urllib.request.urlopen(url, timeout=60).status
    except urllib.error.HTTPError as error:
        return error.code


def run(w) -> None:
    page = w.page
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    traffic = Traffic(page)
    pen = next(e["id"] for e in w.catalogue if e["name"] == "Ballpoint pen")
    mini = next(e["id"] for e in w.catalogue if e["name"] == "Mini PC with monitor")
    for _ in range(3):
        page.click("[data-testid=workshop-add-right]")
        page.wait_for_timeout(1500)
    wanted = ["plotter_a3", "plotter_corexy_400", "pick_place_scara", mini]
    w.order([*wanted, pen])
    w.open_parcels()
    first, second, third, pc = (w.item(i) for i in wanted)
    laptop = w.item("laptop")
    w.put_on(w.item(pen), second)
    boards = [switch_on(w, first), switch_on(w, second)]
    for computer, machine in ((laptop, first), (pc, second)):
        w.select(computer)
        page.select_option("[data-testid=item-link]", machine)
        page.wait_for_timeout(1500)
    _developer(w, True)

    def start(app: str) -> None:
        page.click("[data-testid=taskbar-start]")
        page.click(f"[data-testid=start-{app}]")
        page.wait_for_timeout(700)

    # Two different desktops.
    open_laptop(w, laptop)
    for app in ("control", "simulation", "notes", "monitor"):
        start(app)
    page.click("[data-testid=minimise-simulation]") if page.is_visible("[data-testid=minimise-simulation]") else page.dblclick("[data-testid=task-simulation]")
    page.click("[data-testid=task-notes]")
    page.click("[data-testid=maximise-notes]")
    page.wait_for_timeout(1500)
    one = windows(w)
    page.click("[data-testid=computer-back]")
    open_laptop(w, pc)
    for app in ("browser", "calculator", "control"):
        start(app)
    page.wait_for_timeout(1500)
    two = windows(w)
    page.click("[data-testid=computer-back]")
    page.wait_for_timeout(800)
    sent = len(traffic.lines)
    reload(w)
    for computer, before in ((laptop, one), (pc, two)):
        open_laptop(w, computer)
        w.wait("its windows to come back", lambda: len(windows(w)) == len(before), 60)
        w.check(_same(windows(w), before), "a laptop restores its own desktop", computer=computer, before=before, after=windows(w))
        w.screenshot(f"restored-{computer}")
        page.click("[data-testid=computer-back]")
        page.wait_for_timeout(800)
    page.wait_for_timeout(4000)
    said = sorted({line for _, line in traffic.lines[sent:]})
    w.check(all(line.strip() in ("?", "") for line in said), "coming back sent no command", lines=said)

    # A smaller screen, and back.
    open_laptop(w, laptop)
    page.click("[data-testid=maximise-notes]")
    page.wait_for_timeout(500)
    wide = windows(w)
    page.set_viewport_size({"width": 820, "height": 560})
    page.wait_for_timeout(1500)
    desk = page.locator("[data-testid=desktop]").evaluate("e => [e.clientWidth, e.clientHeight]")
    small = windows(w)
    w.check(all(0 <= r["box"][0] and r["box"][0] + 60 <= desk[0] and 0 <= r["box"][1] and r["box"][1] + 24 <= desk[1] for r in small if r["shown"]), "every title bar stays in reach", desk=desk, windows=small)
    w.screenshot("small")
    page.set_viewport_size({"width": 1280, "height": 800})
    page.wait_for_timeout(1500)
    w.check(_same(windows(w), wide), "the large layout returns")
    for percent in (125, 150):  # browser zoom: fewer CSS pixels, each one larger
        session = page.context.new_cdp_session(page)
        session.send("Emulation.setDeviceMetricsOverride", {"width": 1920 * 100 // percent, "height": 1080 * 100 // percent, "deviceScaleFactor": percent / 100, "mobile": False})
        page.wait_for_timeout(1200)
        w.screenshot(f"scale-{percent}")
        session.send("Emulation.clearDeviceMetricsOverride")
        session.detach()
    page.set_viewport_size({"width": 1280, "height": 800})

    # A developer's window goes away with the mode and comes back with it.
    _developer(w, False)
    open_laptop(w, laptop)
    w.check("simulation" not in [r["id"] for r in windows(w)] and page.locator("[data-testid=computer] iframe").count() == 0, "a hidden app loads nothing")
    _developer(w, True)
    open_laptop(w, laptop)
    w.check("simulation" in [r["id"] for r in windows(w)], "its window is remembered")

    # The copied address is the board's own, and outside software moves this machine with it.
    to_front(w, "control")
    page.click("[data-testid=maximise-control]")
    w.wait("the control app to connect", lambda: page.inner_text("[data-testid=control-state]").lower().startswith("connected"))
    page.locator("[data-testid=host-connections] summary").click()
    copied = []
    for button in page.locator("[data-testid=host-connections] button[aria-label^=Copy]").all():
        button.click()
        page.wait_for_timeout(400)
        copied.append(page.evaluate("() => navigator.clipboard.readText()"))
    directory = [u["url"] for u in board_of(w, first)["urls"]]
    http = next(u for u in copied if u.startswith("http"))
    ws = next(u for u in copied if u.startswith("ws"))
    plain = lambda url: url.replace("localhost", "127.0.0.1").rstrip("/").removesuffix("/command")
    w.check({plain(http), plain(ws)} <= {plain(u) for u in directory}, "both copied addresses are the board's", copied=copied, directory=directory)
    tip = lambda machine=first: w.get(f"/sessions/{board_of(w, machine)['session_id']}/state")["machine"]["tool"]["tip_mm"]
    before = tip()
    with connect(ws if ws.endswith("/command") else ws.rstrip("/") + "/command", open_timeout=60, ping_interval=None) as outside:
        outside.send("G91 G0 X7 F1200\nG90\n")
        w.wait("the machine to follow outside software", lambda: abs(tip()[0] - before[0] - 7) < 0.1, 120)
    w.wait("the laptop to show it", lambda: "X" in page.inner_text("[data-testid=control-position]"), 30)
    w.check(True, "outside software moved the machine through the copied address", http_status=http_status(http))

    # The console over a restart of the board.
    console = "[data-testid=control-input]"
    w.send("M114", 1500)
    page.fill(console, "G91 G0 X3 unfinished")
    page.focus(console)
    page.keyboard.press("ArrowUp")
    w.check(page.input_value(console) == "M114", "the history holds the sent line")
    page.keyboard.press("ArrowDown")
    w.check(page.input_value(console) == "G91 G0 X3 unfinished", "the unfinished line returns")
    seen = len(w.errors)
    urllib.request.urlopen(urllib.request.Request(f"{w.api_url}/boards/{boards[0]}/restart", data=b"{}", headers={"content-type": "application/json"}, method="POST")).close()
    w.wait("the loss of the connection to show", lambda: not page.inner_text("[data-testid=control-state]").lower().startswith("connected"), 120)
    page.focus(console)
    page.keyboard.press("Enter")
    said = w.wait("the console to say why", lambda: page.locator("[data-testid=control-refusal]").all_inner_texts(), 20)
    w.screenshot("disconnected")
    w.check(said[0].startswith("Not sent"), "Enter is answered while the board is away", says=said)
    w.wait("the connection to come back", lambda: page.inner_text("[data-testid=control-state]").lower().startswith("connected"), 300)
    page.wait_for_timeout(3000)
    w.errors[seen:] = [e for e in w.errors[seen:] if "WebSocket" not in e and "503" not in e]
    w.check(traffic.sent("G91 G0 X3 unfinished") == [] and page.input_value(console) == "G91 G0 X3 unfinished", "nothing is sent by the reconnection")
    page.fill(console, "")
    page.focus(console)
    page.keyboard.press("ArrowUp")
    w.check(page.input_value(console) == "M114", "the unsent line is not in the history")
    page.fill(console, "")

    # One job runs, one is paused, one machine is off. The program comes in by the keyboard alone.
    program = w.folder / "long.gcode"
    program.write_text(LONG_JOB)

    def play_long() -> None:
        with page.expect_file_chooser() as chooser:
            page.focus("[data-testid=control-import]")
            page.keyboard.press("Enter")
        chooser.value.set_files(str(program))
        page.wait_for_selector("[data-testid=control-editor-text]")
        page.keyboard.press("Control+s")
        w.wait("the program to be playable", lambda: page.is_visible('[data-testid="play-long.gcode"]') and page.is_enabled('[data-testid="play-long.gcode"]'), 600)
        page.focus('[data-testid="play-long.gcode"]')
        page.keyboard.press("Enter")

    play_long()
    w.wait("the first job to run", lambda: page.is_enabled("[data-testid=control-hold]"), 120)
    page.wait_for_timeout(2000)
    page.click("[data-testid=control-hold]")
    page.wait_for_timeout(1000)
    page.click("[data-testid=computer-back]")
    open_laptop(w, pc)
    to_front(w, "control")
    w.wait("the second control app to connect", lambda: page.inner_text("[data-testid=control-state]").lower().startswith("connected"))
    play_long()
    page.wait_for_timeout(4000)
    starts = traffic.starts()
    w.check(len(starts) == 2 and starts[0][0] != starts[1][0], "each job went to its own board, once", starts=starts)
    # The monitor stands beside a console, which is what hears that the first machine is on hold.
    page.click("[data-testid=computer-back]")
    open_laptop(w, laptop)
    to_front(w, "control")
    w.wait("the first control app to connect again", lambda: page.inner_text("[data-testid=control-state]").lower().startswith("connected"))

    def count(ms: int) -> dict:
        begin, sockets = len(traffic.requests), len(traffic.sockets)
        page.wait_for_timeout(ms)
        paths = {}
        for method, url in traffic.requests[begin:]:
            if "/api/" in url:
                key = f"{method} {url.split('/api/v1')[-1].split('?')[0]}"
                paths[key] = paths.get(key, 0) + 1
        return {"sockets": len(traffic.sockets) - sockets, "requests": paths}

    quiet = count(20_000)
    start("monitor")
    phase = lambda item: page.get_attribute(f"[data-testid=monitor-{item}]", "data-phase")
    w.wait("the monitor to tell the three machines apart", lambda: [phase(i) for i in (first, second, third)] == ["paused", "running", "off"], 60)
    during = count(20_000)
    w.screenshot("monitor")
    emit("progress", monitor=page.inner_text("[data-testid=machine-monitor]"))
    page.click("[data-testid=close-monitor]")
    after = count(20_000)
    w.check(during["sockets"] == 0 and set(during["requests"]) <= set(quiet["requests"]) | set(after["requests"]), "the monitor opens no connection and asks nothing", before=quiet, during=during, after=after)
    start("monitor")
    page.locator(f"[data-testid=monitor-{second}] button").first.click()
    page.click(f"[data-testid=monitor-control-{second}]")
    w.wait("control to change to the other machine", lambda: page.locator("[data-testid=control-app]").count() and boards[1] in page.inner_text("[data-testid=control-app]"), 60)
    start("monitor")
    w.wait("the row nobody listens to to say so", lambda: phase(first) == "caution" and "no pen" in page.inner_text(f"[data-testid=monitor-{first}]"), 60)
    page.locator(f"[data-testid=monitor-{first}] button").first.click()
    page.click(f"[data-testid=monitor-control-{first}]")
    w.wait("control of the chosen machine", lambda: page.locator("[data-testid=control-app]").count() and boards[0] in page.inner_text("[data-testid=control-app]"), 60)
    w.wait("its connection", lambda: page.inner_text("[data-testid=control-state]").lower().startswith("connected"))

    # Closing the lid ends a held jog.
    page.click("[data-testid=control-abort]")
    page.wait_for_timeout(3000)
    if page.locator("[data-testid=control-unlock]").count():
        page.click("[data-testid=control-unlock]")
    w.wait("the jog pad", lambda: page.is_enabled("[data-testid=jog-x-plus]"), 120)
    page.select_option("[data-testid=jog-feed]", "300")
    key = page.locator("[data-testid=jog-x-plus]")
    key.scroll_into_view_if_needed()
    box = key.bounding_box()
    before = tip()
    page.mouse.move(box["x"] + box["width"] / 2, box["y"] + box["height"] / 2)
    page.mouse.down()
    w.wait("the jog to move", lambda: tip()[0] > before[0] + 4, 60)
    sent = len(traffic.lines)
    page.evaluate("() => document.querySelector('[data-testid=computer-close]').click()")
    page.wait_for_timeout(3000)
    rest = tip()
    page.wait_for_timeout(4000)
    page.mouse.up()
    w.check(tip() == rest, "closing the lid stopped the jog", at=rest, sent=[line for _, line in traffic.lines[sent:]][:4])
    emit("progress", summary=json.dumps({"boards": boards}))
