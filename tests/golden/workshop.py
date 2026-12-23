"""What a player does in the workshop, as steps the golden scenarios share."""
import time
import json
import struct
import urllib.error
import urllib.request


def emit(kind: str, **fields) -> None:
    print(json.dumps({"type": kind, **fields}), flush=True)


class Workshop:
    def __init__(self, page, api_url: str, ui_url: str, folder):
        self.ui_url = ui_url
        self.page, self.api_url, self.folder = page, api_url, folder
        self.errors: list[str] = []
        page.on("pageerror", lambda error: self.errors.append(str(error)))
        # Headless machines often have no audio device; that console line says nothing about the page.
        page.on("console", lambda message: self.errors.append(f"{message.text} {message.location.get('url', '')}")
                if message.type == "error" and "AudioContext" not in message.text else None)
        # A loaded machine can take minutes to answer a click; waiting longer changes no check.
        page.set_default_timeout(180_000)
        page.goto(ui_url + "/workshop", timeout=600_000)
        page.wait_for_timeout(5000)
        self.catalogue = self.get("/shop/catalogue")["items"]

    def get(self, path: str):
        # A busy simulator answers 503 for a while; reading again changes nothing.
        for attempt in range(180):
            try:
                with urllib.request.urlopen(self.api_url + path) as answer:
                    return json.load(answer)
            except urllib.error.HTTPError as error:
                if error.code != 503 or attempt == 179:
                    raise
                self.page.wait_for_timeout(2000)

    def delete(self, path: str) -> None:
        urllib.request.urlopen(urllib.request.Request(self.api_url + path, method="DELETE")).close()

    def put(self, path: str, body: dict) -> None:
        request = urllib.request.Request(self.api_url + path, data=json.dumps(body).encode(), method="PUT",
                                         headers={"content-type": "application/json"})
        # Setting a value twice is harmless, and a simulator that is busy answers 503 for a while.
        for attempt in range(180):
            try:
                urllib.request.urlopen(request).close()
                return
            except urllib.error.HTTPError as error:
                if error.code != 503 or attempt == 179:
                    raise
                self.page.wait_for_timeout(5000)

    def dose_peak(self, workpiece_id: str) -> float:
        """The largest laser dose on a workpiece, J/mm2 (the SBHF heightfield's top layer)."""
        with urllib.request.urlopen(f"{self.api_url}/sessions/{self.session()}/workpieces/{workpiece_id}/layers/dose") as answer:
            data = answer.read()
        width, height = struct.unpack_from("<II", data, 8)
        return max(struct.unpack_from(f"<{width * height}f", data, 64), default=0.0)

    def check(self, condition, what: str, **evidence) -> None:
        if not condition:
            raise AssertionError(f"{what}: {evidence}")
        emit("progress", check=what, **evidence)

    def wait(self, what: str, probe, seconds: int = 300):
        for _ in range(seconds):
            try:
                value = probe()
            except (IndexError, KeyError, TypeError):
                value = None  # the state it reads is not there yet (a slow machine); the timeout below still ends a real failure
            if value:
                return value
            self.page.wait_for_timeout(1000)
        raise AssertionError(f"timed out waiting for {what}")

    def items(self) -> dict:
        return self.get("/workshops/default")["items"]

    def item(self, catalogue_id: str) -> str:
        return next(i["item_id"] for i in self.items().values() if i["catalogue_id"] == catalogue_id)

    def session(self):
        # A stopped board keeps its session id, so only a live board counts.
        return next((b["session_id"] for b in self.get("/boards")["items"]
                     if b.get("session_id") and b["status"]["state"] != "stopped"), None)

    def pieces(self) -> list:
        # While a simulator starts or replays its journal it cannot tell; "no parts" must never stand for that.
        for _ in range(900):
            session = self.session()
            if not session:
                return []
            try:
                return self.get(f"/sessions/{session}/workpieces")["items"]
            except urllib.error.HTTPError as error:
                if error.code != 503:
                    raise
            self.page.wait_for_timeout(1000)
        raise AssertionError("the simulator stayed unavailable")

    def computer(self, app: str) -> None:
        # The laptop is a 3D object; the development hook stands in for the click on it.
        self.page.wait_for_function("() => window.__workshop !== undefined", timeout=300_000)
        self.page.evaluate("() => window.__workshop.open_computer()")
        self.page.wait_for_timeout(800)
        icon = self.page.locator(f"[data-testid=icon-{app}]")
        self.page.click(f"[data-testid={'icon' if icon.is_visible() else 'task'}-{app}]")
        self.page.wait_for_timeout(1000)

    def close_computer(self) -> None:
        if self.page.locator("[data-testid=computer-close]").count():
            self.page.click("[data-testid=computer-close]")
            self.page.wait_for_timeout(1000)

    def order(self, catalogue_ids: list) -> None:
        self.computer("browser")
        for wanted in catalogue_ids:
            name = next(entry["name"] for entry in self.catalogue if entry["id"] == wanted)
            self.page.fill("[data-testid=shop-search]", name)
            self.page.click(f"[data-testid=basket-add-{wanted}]")
            self.page.wait_for_timeout(800)
        if not self.page.locator("[data-testid=shop-basket]").count():
            self.page.click("[data-testid=shop-basket-toggle]")
        before = len(self.items())
        self.page.click("[data-testid=shop-checkout]")
        self.wait("the parcels to arrive", lambda: len(self.items()) > before)
        # Checkout closes the computer itself, to show the parcels.
        self.page.wait_for_selector("[data-testid=computer-close]", state="detached")
        self.page.wait_for_timeout(1500)

    def sealed_parcels(self) -> list:
        return [i["item_id"] for i in self.items().values()
                if i["catalogue_id"].startswith("parcel") and i["location"] != "trash"]

    def open_parcels(self) -> None:
        for _ in range(8):
            sealed = self.sealed_parcels()
            if not sealed:
                return
            unbox = self.page.locator("[data-testid=open-all-parcels], [data-testid=unbox]")
            # On a loaded machine the camera may still be gliding when the click lands, so look again and click again.
            for _ in range(6):
                if unbox.count():  # the camera goes to a fresh delivery by itself
                    break
                if "floor" in self.items()[sealed[0]]["location"]:
                    # A pallet stands on the floor, below the bench views; the bar above the room opens it.
                    self.page.click("[data-testid=workshop-parcels]")
                else:
                    at = self.page.evaluate("id => window.__workshop.screen_position(id)", sealed[0])
                    # The hook answers in canvas coordinates; the canvas sits below the page header.
                    corner = self.page.locator("canvas").first.bounding_box()
                    self.page.mouse.click(corner["x"] + at["x"], corner["y"] + at["y"])
                self.page.wait_for_timeout(2500)
            if not unbox.count():
                raise AssertionError(f"clicking parcel {sealed[0]} never offered to open it")
            every = self.page.locator("[data-testid=open-all-parcels]")
            if every.count():
                self.page.click("[data-testid=open-all-parcels]")
            else:
                # Enter opens the parcel in view at once.
                self.page.keyboard.press("Enter")
            self.wait("a parcel to open", lambda: len(self.sealed_parcels()) < len(sealed))
            # Unpacking a machine goes on to create its board and definition.
            self.steady("the unpacking to finish", lambda: len(self.items()), quiet_s=8)
        raise AssertionError("parcels stayed sealed")

    def select(self, item_id: str) -> None:
        self.page.wait_for_function("() => typeof window.__workshop?.select === 'function'", timeout=300_000)
        self.page.evaluate("id => window.__workshop.select(id)", item_id)
        self.page.wait_for_timeout(600)

    def put_on(self, item_id: str, machine_id: str) -> None:
        self.select(item_id)
        self.page.select_option("[data-testid=put-on-machine]", machine_id)
        # Saving can take longer than any fixed pause on a software renderer.
        self.wait(f"{item_id} to be on the machine", lambda: "on_machine" in self.items()[item_id]["location"], 120)
        self.page.wait_for_timeout(1000)

    def enter_machine(self, machine_id: str) -> None:
        """Go into a machine the way a player does: select it, then click its core (the work area) in the room."""
        self.page.keyboard.press("Escape")  # step back to the room first, as a player would
        self.page.wait_for_timeout(2500)
        self.select(machine_id)
        x, y, box = self._canvas_xy(machine_id)
        self.page.mouse.click(x, y)
        self.page.wait_for_timeout(1200)

    # The order of the tools along the rail of the machine view.
    RAIL = ("taped", "glued", "screwed", "vised", "clamped", "vacuum", "magnetic", "wrench")

    def rail_do(self, machine_id: str, tool: str, done, what: str, aim: str | None = None) -> None:
        """Go into the machine, take a tool from the rail by keyboard and use it on things until `done`."""
        rail_in_view = lambda: self.page.evaluate("name => window.__workshop.where(name)", f"rail:{tool}") is not None
        self.enter_machine(machine_id)
        self.page.wait_for_timeout(800)
        if not rail_in_view():
            # The click on the machine's middle can land on a tool mounted there; the panel's button is the other way in.
            self.select(machine_id)
            self.page.get_by_role("button", name="Open the machine view").click()
            self.page.wait_for_timeout(1500)
        self.page.evaluate("document.activeElement && document.activeElement.blur()")
        self.wait("the tool rail to be in view", rail_in_view, 120)
        for _ in range(self.RAIL.index(tool) + 1):
            self.page.keyboard.press("u")
        for _ in range(8):
            if done():
                break
            if aim is not None:
                ax, ay, _ = self._canvas_xy(aim)
                self.page.mouse.move(ax, ay)
            self.page.evaluate("document.activeElement && document.activeElement.blur()")  # keys typed while a frame or a control holds focus never reach the room
            if tool != "wrench":
                self.page.keyboard.press("n")
            self.page.keyboard.press("Enter")
            # The command is queued behind any earlier one; pressing again before it lands would undo it (a second use toggles the hold).
            for _ in range(12):
                self.page.wait_for_timeout(500)
                if done():
                    break
        self.wait(what, done, 120)
        self.leave_machine_view()
        self.page.wait_for_timeout(800)

    def _canvas_xy(self, item_id: str):
        box = self.page.locator("canvas").first.bounding_box()
        spot = self.page.evaluate("id => window.__workshop.screen_position(id)", item_id)
        return box["x"] + spot["x"], box["y"] + spot["y"], box

    def mount_by_pointer(self, item_id: str, machine_id: str, row: bool = False) -> None:
        """Set a thing on a machine with the pointer alone; things hanging on the wall are carried down to the bench first."""
        page = self.page
        seen = len(self.errors)
        page.keyboard.press("Escape")
        page.focus("[data-testid=workshop-page]")
        location = self.items()[item_id]["location"]
        hung = "wall" in location
        drawer = "drawer" in location
        self.check(True, "mounting by pointer", item=item_id, location=location)
        page.keyboard.press("2" if hung else "3" if drawer else "m" if row else "1")
        page.wait_for_timeout(4000)
        if drawer:
            # Pull the drawer open by clicking its front (the fronts fill the lower part of this view).
            box = page.locator("canvas").first.bounding_box()
            self.screenshot("drawers-level")
            opened = False
            for fy in (0.26, 0.285, 0.32, 0.405, 0.59, 0.21, 0.3, 0.55, 0.75):
                page.mouse.click(box["x"] + box["width"] / 2, box["y"] + box["height"] * fy)
                page.wait_for_timeout(3000)
                if page.evaluate("id => window.__workshop.screen_position(id)", item_id) is not None:
                    opened = True
                    break
                # Wrong drawer: step back to the drawers level, so the next front is in view again.
                page.keyboard.press("Escape")
                page.focus("[data-testid=workshop-page]")
                page.keyboard.press("3")
                page.wait_for_timeout(2500)
            self.check(opened, "the drawer was pulled open by clicking its front")
        x, y, box = self._canvas_xy(item_id)
        page.mouse.move(x, y)
        page.mouse.down()
        if hung or drawer:
            edge = box["y"] + 12 if drawer else box["y"] + box["height"] - 12  # a drawer's view comes up to the bench at the top edge
            page.mouse.move(box["x"] + 640, edge, steps=14)
            page.wait_for_timeout(4000)
        mx, my, _ = self._canvas_xy(machine_id)
        for dx, dy in ((0, 0), (60, 100), (0, 60), (-40, 20), (40, -60)):
            page.mouse.move(mx + dx, my + dy, steps=10)
            page.wait_for_timeout(900)
            page.mouse.up()
            page.wait_for_timeout(1500)
            if "on_machine" in self.items()[item_id]["location"]:
                return
            x, y, _ = self._canvas_xy(item_id)
            page.mouse.move(x, y)
            page.mouse.down()
        page.mouse.up()
        self.wait(f"{item_id} on the machine", lambda: "on_machine" in self.items()[item_id]["location"], 20)
        # A drop the server refuses (outside the work area) is part of trying places: it is a 409, not a fault.
        self.errors[seen:] = [e for e in self.errors[seen:] if "status of 409" not in e]

    def rocker_click(self, machine_id: str) -> None:
        """Press the machine's own power rocker."""
        page = self.page
        page.keyboard.press("Escape")
        page.wait_for_timeout(4000)
        box = page.locator("canvas").first.bounding_box()
        spot = page.evaluate("id => window.__workshop.where('power', id)", machine_id)
        self.check(spot is not None, "the power rocker can be found on screen")
        page.mouse.move(box["x"] + spot["x"], box["y"] + spot["y"], steps=8)  # a real hand arrives first, so the rocker is hovered
        page.wait_for_timeout(500)
        page.mouse.click(box["x"] + spot["x"], box["y"] + spot["y"])
        page.wait_for_timeout(2500)
        if not self.items()[machine_id]["state"]["powered"]:
            # A first press on a machine can only select it; the next one works the rocker.
            page.mouse.click(box["x"] + spot["x"], box["y"] + spot["y"])

    def instrument(self, machine_id: str, back: int) -> None:
        """Use an instrument of the rail, counted from its far end (1 is the last one laid out)."""
        self.select(machine_id)
        self.page.click("[data-testid=item-machine-view]")  # still a card button: entering by pointer from inside the machine view hangs here
        self.page.wait_for_timeout(800)
        self.page.evaluate("document.activeElement && document.activeElement.blur()")
        for _ in range(back):
            self.page.keyboard.press("Shift+U")
        self.page.keyboard.press("Enter")
        self.page.wait_for_timeout(1500)
        self.leave_machine_view()
        self.select(machine_id)

    def leave_machine_view(self) -> None:
        """Press Escape once per step back (an open control dock, the held tool, then the view) until the view is left."""
        for _ in range(5):
            if not self.page.locator("[data-testid=machine-view-leave]").count():
                return
            self.page.keyboard.press("Escape")
            self.page.wait_for_timeout(300)

    def hold(self, machine_id: str, stock_id: str, hold: str) -> None:
        """Set how a blank is held; using the tool that holds it again takes it off."""
        now = self.items()[stock_id]["state"]["hold"]
        if now == hold:
            return
        self.rail_do(machine_id, now if hold == "resting" else hold, lambda: self.items()[stock_id]["state"]["hold"] == hold, f"{stock_id} to be {hold}")

    def connect_control(self) -> None:
        self.computer("control")
        self.wait("the control app to connect", lambda: self.page.inner_text("[data-testid=control-state]").lower().startswith("connected"))

    def send(self, line: str, pause_ms: int = 2500) -> None:
        self.page.fill("[data-testid=control-input]", line)
        self.page.click("[data-testid=control-send]")
        self.page.wait_for_timeout(pause_ms)

    def steady(self, what: str, read, quiet_s: float = 20, timeout_s: int = 600):
        """Waits until a value has not changed for a while and returns it."""
        seen = {"value": None, "since": 0.0}

        def still() -> bool:
            value = read()
            if value != seen["value"] or not seen["since"]:
                seen.update(value=value, since=time.monotonic())
            return time.monotonic() - seen["since"] > quiet_s

        self.wait(what, still, timeout_s)
        return seen["value"]

    def settle(self, quiet_s: float = 20) -> None:
        """Waits until queued moves are done: the program offers Home again and the position stops changing."""
        self.steady("the queued moves to finish", lambda: (self.page.is_enabled("[data-testid=control-home]"), self.page.inner_text("[data-testid=control-position]")), quiet_s)

    def home(self) -> None:
        """Homes and waits until the machine is idle again and its position has stopped changing."""
        self.page.click("[data-testid=control-home]")
        self.page.wait_for_timeout(3000)
        seen = {"text": "", "since": 0.0}

        def settled() -> bool:
            if not self.page.is_enabled("[data-testid=control-home]"):
                seen["since"] = 0.0
                return False
            text = self.page.inner_text("[data-testid=control-position]")
            if text != seen["text"] or not seen["since"]:
                seen.update(text=text, since=time.monotonic())
            return time.monotonic() - seen["since"] > 8

        self.wait("homing to finish", settled, 600)

    def run_program(self, name: str, text: str, seconds: int) -> None:
        program = self.folder / name
        program.write_text(text)
        self.page.set_input_files("[data-testid=control-upload]", str(program))
        play = f'[data-testid="play-{name}"]'
        self.wait("the machine to be ready to play", lambda: self.page.is_visible(play) and self.page.is_enabled(play), 600)
        self.page.click(play)
        self.page.wait_for_timeout(seconds * 1000)

    def screenshot(self, name: str) -> None:
        path = self.folder / f"{name}.png"
        self.page.screenshot(path=str(path))
        emit("artifact", path=str(path))
