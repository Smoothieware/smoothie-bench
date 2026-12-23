"""One isolated Makera commissioning cycle. Run under background-run on a bench development host."""
import argparse
import binascii
import json
import os
import re
from pathlib import Path
import socket
import subprocess
import tempfile
import time
import urllib.request


def packet(line):
    payload = b"\xa1?" if line == "?" else b"\xa2" + line.encode() + b"\n"
    body = (len(payload) + 2).to_bytes(2, "big") + payload
    return b"\x86h" + body + binascii.crc_hqx(body, 0).to_bytes(2, "big") + b"U\xaa"


class Console:
    def __init__(self, sock):
        self.sock = sock
        self.buffer = b""

    def expect_state(self, state, timeout=240):
        # Query the actual board state. A remote simulator can take several seconds of wall
        # time to process one second of steps, especially while homing or probing.
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            reply = self.send("?", 3)
            if "<" + state + "|" in reply:
                return
        raise AssertionError(f"Missing firmware state {state}")

    def send(self, line, seconds=1, until=None):
        self.sock.sendall(packet(line))
        end = time.monotonic() + seconds
        text = ""
        while time.monotonic() < end:
            try:
                block = self.sock.recv(8192)
            except TimeoutError:
                continue
            if not block:
                raise EOFError("board disconnected")
            self.buffer += block
            while len(self.buffer) >= 4:
                if not self.buffer.startswith(b"\x86h"):
                    self.buffer = self.buffer[1:]
                    continue
                size = int.from_bytes(self.buffer[2:4], "big") + 6
                if len(self.buffer) < size:
                    break
                data, self.buffer = self.buffer[:size], self.buffer[size:]
                assert data.endswith(b"U\xaa")
                text += data[5:-4].decode(errors="replace")
            if "ERROR:" in text or "<Alarm" in text or (until and until in text):
                break
        print(json.dumps(dict(type="progress", command=line, reply=text[-700:])), flush=True)
        assert "ERROR:" not in text and "<Alarm" not in text, text
        if until:
            assert until in text, text
        return text


def run(args, folder):
    def api(method, route, body=None):
        request = urllib.request.Request(f"http://127.0.0.1:{args.port}/api/v1/{route}", method=method,
                                         data=None if body is None else json.dumps(body).encode(),
                                         headers={"Content-Type": "application/json"})
        # A stalled simulator can still apply the input. Only repeat idempotent requests.
        for attempt in range(4):
            try:
                with urllib.request.urlopen(request, timeout=90) as response:
                    return json.loads(response.read() or "null")
            except urllib.error.HTTPError as error:
                if method == "POST" or error.code != 503 or attempt == 3:
                    raise
                if json.load(error).get("code") != "simulator_stalled":
                    raise

    machine = args.template
    automatic = machine in ("makera_carvera", "makera_a1s_atc")
    env = dict(os.environ, SMOOTHIE_BENCH__BOARDS__PORT_BASE=str(args.port + 14))
    server = subprocess.Popen([args.bin_dir / "smoothie-bench", "--port", str(args.port), "--data-dir", folder,
                               "--no-ui", "--config", str(Path(folder) / "none.toml"), "--render", "off",
                               "--firmware", args.firmware, "--allow-unpinned-firmware"], env=env)
    try:
        ready_by = time.monotonic() + 60
        while True:
            assert server.poll() is None, "server exited during startup"
            try:
                schema = api("GET", "openapi.json")
                break
            except urllib.error.URLError as error:
                if not isinstance(error.reason, ConnectionRefusedError) or time.monotonic() >= ready_by:
                    raise
                time.sleep(0.5)
        assert schema["openapi"] == "3.1.0" and "get" in schema["paths"]["/health"]
        assert "post" in schema["paths"]["/boards/{id}/sd/image/attach"]
        api("POST", "machines/from_template", dict(template_id=machine, id="m1", name="m1", create_board=True))
        api("POST", "boards/board0/start", {})
        time.sleep(4)
        sessions = api("GET", "sessions")
        session = (sessions["items"] if isinstance(sessions, dict) else sessions)[0]
        path = "sessions/" + (session.get("session_id") or session["id"])
        with socket.create_connection(("127.0.0.1", args.port + 14), 10) as sock:
            sock.settimeout(0.25)
            console = Console(sock)
            send = console.send
            console.expect_state("Idle")
            state = api("GET", path + "/state")["machine"]
            levels = {i["input_id"]: bool(i["level"]) for i in state["inputs"]}
            assert levels["main_button"] == (not automatic) and levels["e_stop"] == automatic, levels
            assert levels["cover_1"] == automatic
            if machine.startswith("makera_z1"):
                assert not levels["cover_2"]
            if automatic:
                send("M6 T2", 480, "Done ATC")
            else:
                send("M6 T2", 65, "Please change the tool")
                # The prompt precedes the move to the change station. Pressing during motion is an e-stop.
                console.expect_state("Tool")
                pin = "PC8" if machine.startswith("makera_z1") else "PE13"
                route = f"{path}/inputs/board0/{pin}"
                api("PUT", route, {"level": 0})
                # Wait for several 20 Hz firmware samples, even if simulation runs slowly.
                pressed_at = api("GET", path + "/state")["sim_time_us"]
                deadline = time.monotonic() + 60
                while api("GET", path + "/state")["sim_time_us"] - pressed_at < 250_000:
                    assert time.monotonic() < deadline, "No simulated time during button press"
                    time.sleep(0.05)
                api("PUT", route, {"level": 1})
                send("?", 480, "Done ATC")
                api("DELETE", route)
                console.expect_state("Idle")
                send("M493.2 T1")
            if args.cut:
                console.expect_state("Idle")
                # The chuck centre is 25 mm above the bed. The same pass cuts
                # 3 mm into the top face or 6 mm into the indexed side face.
                api("POST", path + "/workpieces", dict(id="stock", shape=dict(kind="box", size_mm=[64, 16, 24]),
                    origin_in_machine_mm=[-14.5, -8, 6], material="aluminium_6061", pitch_mm=0.2))
                initial = api("GET", path + "/workpieces/stock/stats")["workpiece"]
                assert initial["removed_mm3"] == 0 and abs(initial["volume_mm3"] - 24576) < 1, initial
                # Indicate the fixture after homing. The switch trip angle varies with
                # step delivery latency. Require the index move to reach the physical target.
                start = api("GET", path + "/state")["machine"]["axes"][3]["position"]
                print(json.dumps(dict(type="progress", rotary_after_homing=start)), flush=True)
                send("G91", 60, "ok")
                send(f"G0 A{float(args.cut) - start:.4f}", 60, "ok")
                send("G90", 60, "ok")
                console.expect_state("Idle")
            send("M3 S12000", 7)
            for _ in range(10):
                time.sleep(2)
                sample = re.search(r"Current RPM:\s*(\d+)", send("M957", 90, "Current RPM:"))
                if sample and abs(int(sample[1]) - 12000) < 600:
                    break
            else:
                raise AssertionError("Spindle failed to settle within five percent of target")
            state = api("GET", path + "/state")["machine"]
            assert any(p["is_on"] and p["peripheral_id"] == "spindle" for p in state["peripherals"]), state["peripherals"]
            if args.cut:
                actual = state["axes"][3]["position"]
                print(json.dumps(dict(type="progress", rotary_degrees=actual)), flush=True)
                assert abs(actual - float(args.cut)) < 0.5, actual
                send("G53 G0 X-190 Y-125", 8)
                send("G53 G1 Z-108 F800", 8)
                send("G53 G1 X-150 F600", 8)
            send("M5", 4)
            console.expect_state("Idle")
            if args.cut:
                stats = api("GET", path + "/workpieces/stock/stats")["workpiece"]
                print(json.dumps(dict(type="result", angle=args.cut, removed_mm3=stats["removed_mm3"])))
                # A 6 mm end mill sweeps a 40 mm slot plus the two round ends.
                depth = 3 if args.cut == "0" else 6
                expected = depth * (40 * 6 + 3.14159 * 9)
                assert abs(stats["removed_mm3"] - expected) < expected * 0.1, stats
            elif not automatic:
                assert "[PRB:" in send("M491", 480, "Done ATC")
            console.expect_state("Idle")
            print(json.dumps(dict(type="result", machine=machine, inputs=levels)))
    finally:
        server.terminate()
        try:
            server.wait(15)
        except subprocess.TimeoutExpired:
            server.kill()
            server.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--firmware", default=str(Path(__file__).resolve().parents[2] / "out/firmware/smoothie-bench-firmware"))
    parser.add_argument("--template", required=True, choices=sorted(p.name for p in
        (Path(__file__).resolve().parents[2] / "crates/bench_config/templates").glob("makera_*")))
    parser.add_argument("--cut", choices=["0", "90"])
    args = parser.parse_args()
    if args.cut and args.template != "makera_carvera":
        parser.error("The cutting path uses Carvera machine coordinates")
    with tempfile.TemporaryDirectory(dir=args.scratch) as folder:
        run(args, folder)
