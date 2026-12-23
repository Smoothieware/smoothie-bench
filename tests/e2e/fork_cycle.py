"""Six-fork board regression with synthetic fittings. Use fork_remote.sh with websockets 15+."""

import argparse
from contextlib import ExitStack
import json
import math
import os
from pathlib import Path
import random
import re
import signal
import socket
import subprocess
import tempfile
import time
import urllib.request as u
from websockets.sync.client import connect

from fork_profile import verify
from fork_trace import verify_obstruction, verify_trace
from fork_workshop import fit, library, rack_of


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--film", action="store_true", help="Record live Machine View with hardware Vulkan.")
    parser.add_argument("--render-scenes", action="store_true", help="Compare the GPU renderer with each settled pose.")
    parser.add_argument("--camera", choices=("front", "rear", "side", "overhead", "spindle"), default="front")
    parser.add_argument("mode", choices=["exact", "fast"])
    interruptions = parser.add_mutually_exclusive_group()
    interruptions.add_argument("--blocked-entry", action="store_true",
                               help="Try a sideways pickup, back out, then pick up and return the probe.")
    interruptions.add_argument("--reset-in-fork", action="store_true",
                        help="Interrupt the first pickup between the jaws and check the new generation.")
    parser.add_argument("--resolution", choices=["optimized", "full"], default="optimized")
    for name in ("runtime", "ui", "scratch", "firmware"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    mode = args.mode
    runtime = args.runtime
    ui = args.ui
    mid = "fork_pilot"
    if not (args.scratch / ".scratch-reaper").is_file():
        parser.error("Use a marked scratch directory")
    folder = Path(tempfile.mkdtemp(dir=args.scratch, prefix=mode + "-"))
    with library(folder, runtime, ui) as shop:
        purchases, definition = fit(shop, "pilot", mid, None)
    (folder / "purchases.json").write_text(json.dumps(purchases, indent=2))
    capture = ExitStack()
    page = None
    if args.film:
        from fork_film import bind_board, record
        bind_board(folder)

    def api(route, data=None, method="GET", *, initial_state=False, revision=None):
        headers = {"Content-Type": "application/json"}
        if revision is not None:
            headers["If-Match"] = revision
        req = u.Request(
            f"http://127.0.0.1:{port}/api/v1/" + route,
            data=None if data is None else json.dumps(data).encode(),
            headers=headers,
            method=method,
        )
        attempts = 60 if initial_state else 12 if method == "GET" else 3
        for attempt in range(attempts):
            try:
                with u.urlopen(req, timeout=25) as r:
                    return json.loads(r.read() or "null"), r.headers.get("etag")
            except u.HTTPError as e:
                reason = e.read()[:400]
                if (method == "POST" and route.endswith("/workpieces") and e.code == 503
                        and b"the workpiece was created but no snapshot described it in time" in reason):
                    # The stock already exists. Never send a second POST.
                    print(json.dumps(dict(type="warning", route=route, awaiting_stock=data["id"])), flush=True)
                    return settled_snapshot("stock", stock=data)["workpiece"], None
                transient = any(code in reason for code in (b"simulator_stalled", b"inspection_busy"))
                if initial_state:
                    transient = b"the simulator has not published a snapshot yet" in reason
                # Only this absolute setting is safe to repeat after a lost
                # acknowledgement. Never resend a motion or a reset.
                repeatable = method == "GET" or (
                    method == "PUT" and route.endswith("/probe_pacing") and data == "lockstep"
                )
                if not repeatable or e.code != 503 or attempt + 1 == attempts or not transient:
                    raise RuntimeError(reason) from e
                print(json.dumps(dict(type="warning", route=route, retry=attempt + 1)), flush=True)
                time.sleep(1)

    with socket.socket() as a, socket.socket() as b, socket.socket() as c:
        a.bind(("127.0.0.1", 0))
        port = a.getsockname()[1]
        bp = random.randrange(15500, 29000)
        b.bind(("127.0.0.1", bp))
        c.bind(("127.0.0.1", bp + 1))
    log = (folder / "run.log").open("w")
    (folder / "settings.toml").write_text(f'[boards]\nemulation = "{mode}"\n')
    print(json.dumps(dict(type="artifact", path=str(folder), mode=mode)), flush=True)
    server = subprocess.Popen(
        [
            runtime / "smoothie-bench",
            "--port",
            str(port),
            "--bind",
            "127.0.0.1",
            "--data-dir",
            folder,
            "--config",
            folder / "settings.toml",
            "--ui-dir",
            ui,
            "--render",
            "gpu" if args.render_scenes else "off",
            "--simulate",
            mid,
            "--board",
            "--board-port-base",
            str(bp),
            "--firmware",
            args.firmware.resolve(),
        ],
        stdout=log,
        stderr=log,
        start_new_session=True,
    )

    def stop(*args):
        raise SystemExit(1)

    signal.signal(signal.SIGTERM, stop)
    route = "sessions/live_" + mid

    board_position = None
    commanded_open = None

    def settled_snapshot(label, *, stock=None):
        # The command socket and simulator publish independently. Wait for
        # the board's final pose without repeating any motion or probe.
        if board_position is None:
            return api(route + "/state", initial_state=True)[0]
        with connect(f"ws://127.0.0.1:{port}/api/v1/ws", proxy=None, close_timeout=1) as stream:
            stream.send(json.dumps(dict(type="hello", client="fork-cycle", api_version=1)))
            topic = dict(kind="machine_state", session_id="live_" + mid, hz=10)
            stream.send(json.dumps(dict(type="subscribe", id="pose", topics=[topic])))
            deadline = time.monotonic() + 60
            axes = []
            pending_since = None
            while time.monotonic() < deadline:
                event = json.loads(stream.recv(timeout=max(0.1, deadline - time.monotonic())))
                if event["type"] == "error":
                    raise RuntimeError(event)
                if event["type"] != "machine_state":
                    continue
                sample = event["snapshot"]
                if stock is not None:
                    work = sample["workpiece"]
                    if not work or work["id"] != stock["id"]:
                        continue
                    assert work["mode"] == stock["resolution_mode"]
                    assert work["origin_in_machine_mm"] == stock["origin_in_machine_mm"]
                    assert work["bounds_max_mm"] == stock["shape"]["size_mm"]
                    assert work["full_pitch_mm"] == stock["pitch_mm"] and work["removed_mm3"] == 0
                if sample["machine"] is None:
                    return sample
                axes = [x["position"] for x in sample["machine"]["axes"]]
                if any(abs(a - b) > 0.001 for a, b in zip(axes, board_position, strict=True)):
                    continue
                # The input observation is a later board event. Keep evidence
                # of the lag and require confirmation before the next motion.
                machine = sample["machine"]
                now = machine["sim_time_us"]
                if commanded_open is not None:
                    changer, = [p for p in machine["peripherals"] if p["peripheral_id"] == "atc"]
                    if changer["value"] != float(commanded_open):
                        if pending_since is None:
                            pending_since = now
                        assert 0 <= now - pending_since <= 1_000_000, (label, changer)
                        print(json.dumps(dict(type="travel", label=label, time_us=now,
                                              fraction=changer["value"])), flush=True)
                        continue
                stale = [i for i in machine["inputs"]
                         if i["input_id"] in ("holder_present", "drawbar_closed")
                         and i["firmware_read"] != i["level"]]
                if stale or pending_since is not None:
                    if pending_since is None:
                        pending_since = now
                    lag = now - pending_since
                    print(json.dumps(dict(type="feedback", label=label, time_us=now,
                                          observed_lag_us=lag, pending=stale)), flush=True)
                    assert 0 <= lag <= 1_000_000, (label, lag, stale)
                    if stale:
                        continue
                return sample
            raise AssertionError((label, axes, board_position))

    def snapshot(label):
        s = settled_snapshot(label)
        m = s["machine"]
        if m is None:
            raise RuntimeError((label, s.get("warnings"), (folder / "run.log").read_text()[-1200:]))
        row = dict(
            type="result",
            label=label,
            tool=m["tool"],
            axes=[x["position"] for x in m["axes"]],
            time=m["sim_time_us"],
        )
        print(json.dumps(row), flush=True)
        with (folder / "trace.jsonl").open("a") as f:
            f.write(json.dumps(dict(label=label, snapshot=s)) + "\n")
        if args.render_scenes:
            scene = api(f"machines/{mid}/scene.json")[0]
            nodes = [node for node in scene["nodes"] if node["id"].startswith("tool/")]
            setter = [node for node in scene["nodes"] if node["id"].startswith("fixture/setter/")]
            (folder / (label + ".scene.json")).write_text(json.dumps(nodes + setter))
            pad, = [node for node in setter if node["id"].endswith("/pad")]
            assert pad["shape"] == {"cylinder": {"radius": 8, "height": 4}}, pad
            expected_pad = [22, row["axes"][1] - 150, -62]
            assert math.dist(pad["transform"][9:], expected_pad) <= 0.01, (label, pad, expected_pad)
            inventory = m["tool"]["assemblies"]
            assert len(inventory) == 3
            assert {node["id"].split("/")[1] for node in nodes} == {a["assembly_id"] for a in inventory}
            for assembly in inventory:
                prefix = "tool/" + assembly["assembly_id"] + "/"
                groove, = [node for node in nodes if node["id"] == prefix + "groove"]
                if assembly["owner"] == "spindle":
                    tip = m["tool"]["tip_mm"]
                else:
                    assert assembly["owner"] == "pocket"
                    x = {"t1": 40, "t2": 84, "t3": 128}[assembly["slot_id"]]
                    tip = [x, row["axes"][1] - 285, -92]
                expected = [tip[0], tip[1], tip[2] + 46]
                assert math.dist(groove["transform"][9:], expected) <= 0.01, (label, groove, expected)
            if label in ("selected", "probe", "returned", "clear", "loaded3", "loaded2"):
                url = f"http://127.0.0.1:{port}/api/v1/machines/{mid}/cameras/overview/render.png"
                with u.urlopen(url, timeout=60) as response:
                    image = response.read()
                assert image.startswith(b"\x89PNG\r\n\x1a\n")
                (folder / (label + ".camera.png")).write_bytes(image)
        if page is not None:
            page.wait_for_timeout(1200)
            page.evaluate("""label => {
                const follow = document.querySelector('[aria-label="Follow tool"]');
                window.forkTiming.stages.push({label, time_ms: performance.now(),
                    following: follow?.getAttribute('aria-pressed'), status: follow?.title});
            }""", label)
            page.screenshot(path=folder / (label + ".png"), timeout=60000)
        return m["tool"]

    def send(cmd):
        nonlocal board_position, commanded_open
        ws.send(cmd + "\n")
        text = ""
        while True:
            try:
                part = ws.recv(timeout=300)
            except TimeoutError:
                state = api(route + "/state")[0]
                print(json.dumps(dict(type="error", cmd=cmd, partial=text[-250:],
                                      time=state["sim_time_us"], flow=state["flow"],
                                      holds=state["session"]["hold_causes"],
                                      warnings=state["warnings"][-6:])), flush=True)
                raise
            text += part if isinstance(part, str) else part.decode()
            if (
                (
                    text.endswith("\n")
                    and (cmd != "M114.2" or "MCS:" in text)
                    and any(line.startswith("ok") for line in text.splitlines())
                )
                or "alarm" in text.lower()
                or "error" in text.lower()
            ):
                break
        print(json.dumps(dict(type="progress", cmd=cmd, reply=text[-190:])), flush=True)
        assert "alarm" not in text.lower() and "error" not in text.lower(), text
        if cmd in ("M64", "M65"):
            commanded_open = cmd == "M64"
        if cmd == "M114.2":
            position = re.search(r"MCS: X:([-0-9.]+) Y:([-0-9.]+) Z:([-0-9.]+)", text)
            assert position, text
            board_position = tuple(map(float, position.groups()))
        if cmd.startswith("G38.2"):
            result = re.search(r"\[PRB:[^,]+,[^,]+,([-0-9.]+):1\]", text)
            assert result, text
            return float(result[1])

    try:
        time.sleep(15)
        assert server.poll() is None, (folder / "run.log").read_text()[-700:]
        status = api("boards/board0/status")[0]
        assert status["emulation"] == mode, status
        if args.film:
            path = "workshops/default"
            _, revision = api(path)
            api(path + "/commands", dict(command_id="pilot-power", commands=[
                dict(set_power=dict(item_id="item_4", on=True))]), "POST", revision=revision)
            assert api(path)[0]["items"]["item_4"]["state"]["powered"]
            page = capture.enter_context(record(folder, port, args.camera))
        snapshot("start")
        assert api(route + "/probe_pacing", "lockstep", "PUT")[0] == "lockstep"
        for attempt in range(4):
            try:
                connection = connect(
                    f"ws://127.0.0.1:{bp+1}/command",
                    compression=None,
                    proxy=None,
                    ping_interval=None,
                    open_timeout=25,
                    close_timeout=1,
                )
                break
            except (TimeoutError, OSError):
                if attempt == 3:
                    raise
        with connection as ws:
            try:
                print(json.dumps(dict(type="progress", greeting=str(ws.recv(timeout=1)))))
            except TimeoutError:
                pass
            for cmd in [
                "$H",
                "M400",
                "M114.2",
                "G90",
                "G53 G0 X40 Y285",
                "M400",
                "M64",
                "G4 P100",
                "M6 T1",
                "M400",
            ]:
                send(cmd)
            send("M114.2")
            time.sleep(0.5)
            assert snapshot("selected")["active_tool"] is None
            if page is not None and args.camera == "spindle":
                from playwright.sync_api import expect
                follow = page.get_by_role("button", name="Follow tool", exact=True)
                follow.click()
                expect(follow).to_have_attribute("aria-pressed", "true", timeout=10000)
                page.mouse.move(640, 400)
                for _ in range(3):
                    page.mouse.wheel(0, -235)
                    page.wait_for_timeout(500)
                page.mouse.move(90, 730)
            if args.blocked_entry:
                # The socket is clear of the pull stud at Z0. Enter sideways
                # at engagement height instead of descending over the stud.
                for cmd in ("G53 G0 Y240", "G53 G0 Z-52", "G53 G0 Y285", "M400", "M65",
                            "G4 P100", "M400", "M114.2"):
                    send(cmd)
                time.sleep(0.5)
                blocked = snapshot("obstructed")
                assert blocked["active_tool"] is None and blocked["loaded_slot"] is None, blocked
                warning = api(route + "/state")[0]["warnings"]
                assert any(w["code"] == "ATC_INTERFERENCE" for w in warning), warning
                for cmd in ("G53 G0 Y240", "G53 G0 Z0", "M400", "M64", "G4 P100",
                            "G53 G0 Y285", "M400"):
                    send(cmd)
            for cmd in ["G53 G0 Z-52", "M400", "M65", "G4 P100", "M400"]:
                send(cmd)
            send("M114.2")
            time.sleep(0.5)
            assert snapshot("probe")["loaded_slot"] == 1
            if args.blocked_entry:
                for cmd in ("G53 G0 Y240", "G53 G0 Y285", "M400", "M64", "G4 P100",
                            "G53 G0 Z0", "M400", "M114.2"):
                    send(cmd)
                time.sleep(0.5)
                returned = snapshot("returned")
                assert returned["active_tool"] is None and returned["loaded_slot"] is None, returned
                verify_obstruction(folder)
                return
            if args.reset_in_fork:
                for cmd in ("G53 G0 Y273", "M400", "M114.2"):
                    send(cmd)
                time.sleep(0.5)
                before = api(route + "/state")[0]
                api(route + "/reset", {"keep_workpieces": True}, "POST")
                time.sleep(2)
                after = api(route + "/state")[0]
                for name, state in (("before", before), ("after", after)):
                    (folder / (name + ".json")).write_text(json.dumps(state))
                    machine = state["machine"]
                    axes = [axis["position"] for axis in machine["axes"]]
                    assert all(abs(a - b) <= 0.01 for a, b in zip(axes, [40, 273, -52], strict=True)), axes
                    tool = machine["tool"]
                    assert tool["loaded_slot"] == 1 and tool["active_tool"] == "probe_tip_2mm", tool
                    assert tool["rest_tip_part_mm"] == [150, -150, 10], tool
                    print(json.dumps(dict(type="result", label=name, axes=axes, tool=tool,
                                          epoch=machine["epoch"], time=machine["sim_time_us"])))
                assert after["snapshot_id"] != before["snapshot_id"]
                assert after["machine"]["epoch"] == before["machine"]["epoch"] + 1
                return

            def stage(label, n, *commands):
                contact = None
                for c in (*commands, "M400", "M114.2"):
                    result = send(c)
                    if result is not None:
                        contact = result
                time.sleep(0.5)
                tool = snapshot(label)
                assert tool["loaded_slot"] == n, tool
                assert (
                    tool["active_tool"]
                    == {None: None, 1: "probe_tip_2mm", 2: "ball_5mm_2f", 3: "endmill_3mm_2f"}[n]
                )
                return contact

            stage("clear", 1, "G53 G0 Y240", "G53 G0 Z0", "G53 G0 X150 Y150")
            api(
                route + "/workpieces",
                dict(
                    id="fork_stock",
                    name="Fork stock",
                    shape=dict(kind="box", size_mm=[22, 20, 4]),
                    origin_in_machine_mm=[139, -160, 0],
                    material="aluminium_6061",
                    pitch_mm=0.1,
                    resolution_mode=args.resolution,
                ),
                "POST",
            )
            centre = stage("contact", 1, "G53 G0 Z-52", "G91", "G38.2 Z-6 F180", "G90")
            # The 1 mm radius ball reports its centre. Both cutters have the
            # same nominal gauge length, with the setter contact face at Z40.
            surface_z = centre - 1
            assert abs(surface_z + 56) <= 0.01, centre
            for n, x, target in [(1, 40, 3), (3, 128, 2), (2, 84, None)]:
                stage(
                    "return" + str(n),
                    n,
                    "M5",
                    "G4 S1",
                    "G53 G0 Z0",
                    f"G53 G0 X{x} Y240",
                    "G53 G0 Z-52",
                    "G53 G0 Y285",
                )
                stage("empty" + str(n), None, "M64", "G4 P100")
                stage("withdraw" + str(n), None, "G53 G0 Z0")
                if target is None:
                    break
                stage(
                    "seat" + str(target),
                    None,
                    f"M6 T{target}",
                    f"G53 G0 X{40+44*(target-1)} Y285",
                    "G53 G0 Z-52",
                )
                stage("loaded" + str(target), target, "M65", "G4 P100")
                setter_z = stage(
                    "setter" + str(target),
                    target,
                    "G53 G0 Y240",
                    "G53 G0 Z0",
                    "G53 G0 X22 Y150",
                    "G53 G0 Z-15",
                    "G91",
                    "G38.2 Z-10 F180",
                    "G90",
                )
                assert abs(setter_z + 20) <= 0.01, setter_z
                cut_z = surface_z + (setter_z + 20) - 1
                stage(
                    "cut" + str(target),
                    target,
                    "G53 G0 Z0",
                    f"G53 G0 X144 Y{146 if target==3 else 154}",
                    "M400",
                    "M3 S75",
                    "G4 S1",
                    "G53 G0 Z-54",
                    f"G53 G1 Z{cut_z:.3f} F120",
                    "G53 G1 X156 F300",
                    "G53 G0 Z0",
                )
                wp = route + "/workpieces/fork_stock"
                for key, path in [
                    ("section", "inspection/section?axis=x&coordinate_mm=150&quality=settled"),
                    ("stats", "stats"),
                ]:
                    (folder / (key + str(target) + ".json")).write_text(json.dumps(api(wp + "/" + path)[0]))
            (folder / "contacts.json").write_text(json.dumps(api(route + "/probe_results")[0]))
            verify(folder)
            verify_trace(folder, require_feedback=True, require_inventory=True, require_wear=True)
            events = json.loads((folder / "contacts.json").read_text())["items"]
            lengths = [e["tool_length"] for e in events if e["source"] == "tool_setter" and e["is_contact"]]
            assert [r["tool_id"] for r in lengths] == ["endmill_3mm_2f", "ball_5mm_2f"]
            assert all(abs(r["length_mm"] - 30) <= 0.01 for r in lengths), lengths
    finally:
        try:
            capture.close()
        finally:
            log.close()
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=90)
                except subprocess.TimeoutExpired:
                    # The server owns a private session created above.
                    if server.poll() is None:
                        os.killpg(server.pid, signal.SIGKILL)
                        server.wait()
                    raise

    with library(folder, runtime, ui) as shop:
        saved = shop("workshops/default" if args.film else "workshops/pilot")[0]["items"]
        for key, location in purchases.items():
            assert saved[key]["location"] == location, (key, saved[key])
        restored = shop("machines/" + mid)[0]
        assert restored["probes"] == definition["probes"]
        slots = rack_of(restored)["slots"]
        assert slots == rack_of(definition)["slots"], slots
        print(json.dumps(dict(type="result", reloaded=purchases, slots=slots)))


if __name__ == "__main__":
    main()
