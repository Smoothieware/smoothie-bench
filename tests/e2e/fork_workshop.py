"""Fit the six-fork mill in a new workshop and a disposable legacy workshop."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import tomllib
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request


@contextmanager
def library(folder, runtime, ui, *, simulate=None):
    options = []
    with socket.socket() as sock, socket.socket() as http, socket.socket() as ws:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
        if simulate:
            # Keep the original randomized board redirects so recovery sees
            # the same setup. Refuse occupied ports before the board starts.
            board = tomllib.loads((folder / "fleet/board0/board.toml").read_text())
            base, second = [r["host_port"] for r in board["ports"]["redirects"]]
            assert 15500 <= base < 29000 and second == base + 1
            http.bind(("127.0.0.1", base))
            ws.bind(("127.0.0.1", base + 1))
            options = ["--simulate", simulate, "--board", "--board-port-base", str(base)]

    def api(route, data=None, method="GET", revision=None):
        headers = {"Content-Type": "application/json"}
        if revision:
            headers["If-Match"] = revision
        request = urllib.request.Request(
            f"http://127.0.0.1:{port}/api/v1/" + route,
            data=None if data is None else json.dumps(data).encode(), headers=headers, method=method,
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as reply:
                return json.loads(reply.read() or "null"), reply.headers.get("etag")
        except urllib.error.HTTPError as error:
            raise RuntimeError(route, error.code, error.read()[:800]) from error

    with (folder / "library.log").open("a") as log:
        process = subprocess.Popen(
            [runtime / "smoothie-bench", "--firmware", runtime / "smoothie-bench-firmware", "--port", str(port), "--bind", "127.0.0.1", "--data-dir",
             folder, "--config", folder / ("settings.toml" if simulate else "none.toml"),
             "--ui-dir", ui, "--render", "off", *options],
            stdout=log, stderr=log, start_new_session=True,
        )
        try:
            deadline = time.monotonic() + 120
            while True:
                assert process.poll() is None, (folder / "library.log").read_text()[-800:]
                try:
                    api("sessions/live_" + simulate + "/state" if simulate else "shop/catalogue")
                    break
                except (urllib.error.URLError, RuntimeError) as error:
                    if isinstance(error, RuntimeError) and error.args[1] != 503:
                        raise
                    if time.monotonic() >= deadline:
                        raise
                    time.sleep(0.5)
            yield api
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=90)
                except subprocess.TimeoutExpired:
                    import os
                    import signal
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait()
                    raise


def rack_of(definition):
    (rack,) = [p for p in definition["peripherals"] if p["type"] == "tool_changer"]
    assert rack["sequence_hint"] == "drawbar_cycle" and rack["attached_to"] == "y_carriage"
    assert rack["fork"]["escape_mm"] == 35 and rack["fork"]["withdraw_mm"] == 49
    assert [s["position_mm"] for s in rack["slots"]] == [[40 + 44*i, 285, -92] for i in range(6)]
    return rack


def fit(api, shop_id, machine_id, host):
    shop = "workshops/" + shop_id
    route = "machines/" + machine_id
    catalogue = api("shop/catalogue")[0]["items"]
    entries = {item["id"]: item for item in catalogue}

    def command(key, **action):
        tag = api(shop)[1]
        batch = dict(command_id="fork-" + key, commands=[action])
        return api(shop + "/commands", batch, "POST", tag)[0]["changed"]

    def order(name):
        parcel = command(name, place_order=dict(lines=[dict(catalogue_id=name, quantity=1)], slot_id=None))[0]
        changed = command(name + "-open", unpack_parcel=dict(item_id=parcel))
        items = api(shop)[0]["items"]
        return next(key for key in changed if items[key]["catalogue_id"] == name)

    if host is None:
        api("workshops", dict(workshop_id=shop_id), "POST")
        host = order("mill_atc_300")
        api("machines/from_template", dict(template_id="mill_atc_300", id=machine_id,
            name=machine_id, create_board=False), "POST")
        command("attach", attach_machine=dict(item_id=host, machine_id=machine_id, board_ids=[]))
    machine = api(shop)[0]["items"][host]
    assert machine["kind"]["machine"]["machine_id"] == machine_id
    definition, _ = api(route)
    rack = rack_of(definition)
    assert not any(slot["occupied"] for slot in rack["slots"])
    ball = next(item["id"] for item in catalogue if item["sim_tool"] == "ball_5mm_2f" and item["for_sale"])
    fitted = {}
    for n, name in enumerate(("probe_wireless", ball, "endmill_3mm"), 1):
        key = order(name)
        location = dict(on_machine=dict(machine=host, mount=dict(changer_slot=dict(n=n))))
        command(f"seat-{n}", move_item=dict(item_id=key, to=location))
        fitted[key] = location
        # A second client must see the move without a separate definition write.
        rack["slots"][n - 1].update(occupied=True, tool_id=entries[name]["sim_tool"],
                                    workshop_item_id=key, assembly_id="assembly:" + key)
        assert api(route)[0] == definition
    cutter = next(key for key, place in fitted.items()
                  if place["on_machine"]["mount"]["changer_slot"]["n"] == 3)
    spindle = dict(on_machine=dict(machine=host, mount="tool_mount"))
    command("load-flat", move_item=dict(item_id=cutter, to=spindle))
    for history, seated in ((None, False), ("undo", True), ("redo", False), ("undo", True)):
        if history:
            api(shop + "/" + history, method="POST", revision=api(shop)[1])
        location = api(shop)[0]["items"][cutter]["location"]
        assert location == (fitted[cutter] if seated else spindle)
        actual = rack_of(api(route)[0])["slots"]
        assert actual[:2] == rack["slots"][:2] and actual[3:] == rack["slots"][3:]
        assert actual[2]["occupied"] == seated
        assert actual[2].get("workshop_item_id") == (cutter if seated else None)
        assert actual[2].get("assembly_id") == ("assembly:" + cutter if seated else None)
        assert actual[2].get("tool_id") == (entries["endmill_3mm"]["sim_tool"] if seated else None)
        print(json.dumps(dict(type="progress", workshop=shop_id, action=history or "load",
                              cutter=cutter, location=location, pocket=actual[2])))
    # Fit the 40 mm workshop setter and save its probe attachment through
    # the same revision-checked definition route as machine_tooling.ts.
    setter = order("tool_height_sensor")
    width, depth, _ = entries[machine["catalogue_id"]]["size_mm"]
    mount = dict(work_area=dict(x_mm=width / 2 + 22 - 150, y_mm=depth / 2, yaw_deg=0))
    location = dict(on_machine=dict(machine=host, mount=mount))
    command("setter", move_item=dict(item_id=setter, to=location))
    fitted[setter] = location
    assert api(shop)[0]["items"][setter]["location"] == location
    definition, revision = api(route)
    table, = [link for link in definition["tree"]["links"] if link["link_id"] == "y_carriage"]
    bed, = [a["workpiece_mount"] for a in table["attachments"] if "workpiece_mount" in a]
    height = entries["tool_height_sensor"]["size_mm"][2]
    pad_centre = bed["offset"]["translation"][2] + height - 2
    assert pad_centre == -62
    offset = dict(translation=[22, -150, pad_centre], rotation_euler_deg=[0, 0, 0])
    table["attachments"].append(dict(probe_tip=dict(probe_id="tool_setter", offset=offset)))
    definition["probes"].append(dict(probe_id="tool_setter", kind="tool_setter",
        input=definition["probes"][0]["input"], attached_to="tool_setter",
        tip=dict(cylinder=dict(radius=8, height=4)), tool_length_gauge_offset_mm=-30,
        trigger_travel_mm=0, repeatability_mm=0, deploy_pin=None, overtravel_mm=2, debounce_us=0))
    api(route, definition, "PUT", revision)
    assert api(route)[0] == definition
    return fitted, definition


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("runtime", "ui", "scratch", "legacy"):
        parser.add_argument("--" + key, type=Path, required=True)
    args = parser.parse_args()
    assert (args.scratch / ".scratch-reaper").is_file()
    folder = Path(tempfile.mkdtemp(dir=args.scratch, prefix="library-"))
    old = "generic_tool_changer_mill_300_x_300_item_86"
    files = ["machines/" + old + ext for ext in (".toml", ".meta.json")] + ["workshops/default.toml"]
    for path in files:
        (folder / path).parent.mkdir(exist_ok=True)
        shutil.copyfile(args.legacy / path, folder / path)
    cases = [("fresh", "freshmill", None), ("default", old, "item_86")]
    with library(folder, args.runtime, args.ui) as api:
        results = [fit(api, *case) for case in cases]
    for cycle in (1, 2):
        with library(folder, args.runtime, args.ui) as api:
            for (shop, mid, _), (expected, definition) in zip(cases, results):
                items = api("workshops/" + shop)[0]["items"]
                assert all(items[key]["location"] == location for key, location in expected.items())
                actual, _ = api("machines/" + mid)
                assert actual == definition
                print(json.dumps(dict(type="result", workshop=shop, reload=cycle, items=expected,
                    slots=rack_of(actual)["slots"], source_sha256=hashlib.sha256(
                        (args.legacy / files[0]).read_bytes()).hexdigest() if mid == old else None)))


if __name__ == "__main__":
    main()
