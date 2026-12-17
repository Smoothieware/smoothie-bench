"""Steps shared by the golden scenarios about the laptop: its windows, program drafts and the card behind them."""
import os
import urllib.error
import urllib.request
from pathlib import Path


class Traffic:
    """Counts what a page sends: card writes and the lines that reach a board's console."""

    def __init__(self, page):
        self.writes, self.requests, self.lines, self.sockets = [], [], [], []
        page.on("request", self._request)
        page.on("websocket", self._socket)

    def _request(self, request) -> None:
        self.requests.append((request.method, request.url))
        if "/sd/" in request.url and request.method not in ("GET", "HEAD"):
            self.writes.append((request.method, request.url.split("/boards/")[-1]))

    def _socket(self, socket) -> None:
        self.sockets.append(socket.url)
        if "/command" in socket.url:
            socket.on("framesent", lambda payload: self.lines.append((socket.url, payload if isinstance(payload, str) else payload.decode("latin-1"))))

    def starts(self) -> list:
        return [line for line in self.lines if line[1].startswith("play ")]

    def sent(self, text: str) -> list:
        return [line for line in self.lines if line[1].strip() == text]


def board_of(w, machine: str) -> dict:
    board_id = w.items()[machine]["kind"]["machine"]["board_ids"][0]
    return next(b for b in w.get("/boards")["items"] if b["definition"]["board_id"] == board_id)


def switch_on(w, machine: str) -> str:
    """Switches a machine on, waits until its firmware runs and returns its board."""
    w.select(machine)
    w.page.click("[data-testid=item-power]")
    w.wait("the board to run", lambda: board_of(w, machine).get("session_id") and board_of(w, machine)["status"]["state"] == "running", 600)
    return board_of(w, machine)["definition"]["board_id"]


def card_bytes(w, board: str, name: str) -> bytes:
    with urllib.request.urlopen(f"{w.api_url}/boards/{board}/sd/files/gcode/{name}") as answer:
        return answer.read()


def card_names(w, board: str) -> list:
    try:
        return sorted(e["name"] for e in w.get(f"/boards/{board}/sd/files?path=gcode")["items"])
    except urllib.error.HTTPError as error:
        if error.code == 404:  # the folder comes with the first program
            return []
        raise


def outside_edit(w, name: str, data: bytes) -> None:
    """Changes a card file behind the bench's back, keeping its length and modification time."""
    path = next(p for p in Path(w.folder, "data").rglob(name) if p.parent.name == "gcode")
    before = path.stat()
    assert before.st_size == len(data), (before.st_size, len(data))
    path.write_bytes(data)
    os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))


def drag_files(w, paths: list, x: float, y: float, hovering=None) -> None:
    """Drags real files in from the desktop of the host, through the browser's own hit test. `hovering` looks at the page before the drop."""
    data = {"items": [], "files": [str(p) for p in paths], "dragOperationsMask": 1}
    session = w.page.context.new_cdp_session(w.page)
    # A real drag repeats "over" while the pointer rests.
    for kind in ("dragEnter", *["dragOver"] * 6):
        session.send("Input.dispatchDragEvent", {"type": kind, "x": x, "y": y, "data": data})
        w.page.wait_for_timeout(150)
    if hovering is not None:
        hovering()
    session.send("Input.dispatchDragEvent", {"type": "dragOver", "x": x, "y": y, "data": data})
    session.send("Input.dispatchDragEvent", {"type": "drop", "x": x, "y": y, "data": data})
    session.detach()
    w.page.wait_for_timeout(800)


def middle(w, selector: str) -> tuple:
    box = w.page.locator(selector).first.bounding_box()
    return box["x"] + box["width"] / 2, box["y"] + box["height"] / 2


def windows(w) -> list:
    """Every window of the laptop: app, place, whether it shows and which one is in front."""
    return w.page.evaluate("""() => [...document.querySelectorAll('[data-window-id]')].map(e => ({ id: e.dataset.windowId, shown: e.style.display !== 'none',
        max: e.classList.contains('window--maximised'), front: e.classList.contains('window--focused'), z: Number(getComputedStyle(e).zIndex) || 0,
        box: [e.offsetLeft, e.offsetTop, e.offsetWidth, e.offsetHeight] }))""")


def open_laptop(w, laptop: str) -> None:
    w.page.wait_for_function("() => window.__workshop !== undefined", timeout=300_000)
    w.wait("the laptop to be in the room", lambda: w.page.evaluate("id => window.__workshop.screen_position(id) !== null", laptop), 120)
    w.page.evaluate("id => window.__workshop.open_computer(id)", laptop)
    w.page.wait_for_selector("[data-testid=computer]")
    w.page.wait_for_timeout(1200)


def reload(w) -> None:
    w.page.reload(timeout=600_000)
    w.page.wait_for_timeout(4000)


def to_front(w, app: str) -> None:
    """Brings an open app forward from the taskbar, unless it is in front already."""
    if not next((r["front"] for r in windows(w) if r["id"] == app), False):
        w.page.click(f"[data-testid=task-{app}]")
        w.page.wait_for_timeout(500)
