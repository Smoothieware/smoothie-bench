#!/usr/bin/env python3
"""Latency and CPU benchmark of one simulated board: boot, command round trip, jog reaction, idle cost.

Starts a private bench server (own port, empty data folder), orders one machine from a template with its board,
runs it, and measures through the same HTTP and WebSocket doors a host program uses. Prints one JSON object per
measurement (JSON Lines) and a final `summary` object. CPU numbers come from /proc and are per process kind, so
runs stay comparable when the computer is busy; wall numbers are reported too but depend on the load.

    python3 tools/bench_latency.py --bench PATH/smoothie-bench [--firmware PATH] [--template mill_3axis_300]
                                    [--idle-seconds 20] [--rounds 15] [--label before] [--out FILE.json]
"""
import argparse
import re
import base64
import json
import os
import random
import shutil
import signal
import socket
import statistics
import struct
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CLK = os.sysconf("SC_CLK_TCK")


def emit(kind: str, **fields) -> None:
    print(json.dumps({"type": kind, **fields}), flush=True)


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def call(api: str, method: str, path: str, body=None, timeout=60):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(api + path, method=method, data=data, headers={"content-type": "application/json"})
    with urllib.request.urlopen(request, timeout=timeout) as answer:
        raw = answer.read()
        return json.loads(raw) if raw else None


def cpu_seconds(pid: int) -> float:
    try:
        fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
        return (int(fields[11]) + int(fields[12])) / CLK
    except (OSError, IndexError):
        return 0.0


def children(pid: int) -> list[int]:
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            parent = int(Path(f"/proc/{entry.name}/stat").read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, IndexError):
            continue
        if parent == pid:
            found.append(int(entry.name))
    return found


def process_name(pid: int) -> str:
    try:
        return Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[0].decode().rsplit("/", 1)[-1]
    except OSError:
        return "?"


def descendants(root: int) -> list[int]:
    found, pending = [], [root]
    while pending:
        pid = pending.pop()
        found.append(pid)
        pending.extend(children(pid))
    return found


def process_tree_cpu(root: int) -> dict[str, float]:
    """CPU seconds per program name for the server and everything it started."""
    totals: dict[str, float] = {}
    pending = [root]
    while pending:
        pid = pending.pop()
        name = process_name(pid)
        kind = "firmware" if "firmware" in name else "simulator" if name.endswith("-sim") else "server" if pid == root else name
        totals[kind] = totals.get(kind, 0.0) + cpu_seconds(pid)
        pending.extend(children(pid))
    return totals


class Socket:
    """A minimal blocking WebSocket client: text frames out (masked), text frames in."""

    def __init__(self, port: int, path: str, timeout: float):
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=timeout)
        self.sock.settimeout(timeout)
        key = base64.b64encode(os.urandom(16))
        self.sock.sendall(
            b"GET " + path.encode() + b" HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
            b"Sec-WebSocket-Key: " + key + b"\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )
        self.buffer = b""
        while b"\r\n\r\n" not in self.buffer:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise ConnectionError("closed during the handshake")
            self.buffer += chunk
        head, _, self.buffer = self.buffer.partition(b"\r\n\r\n")
        if b" 101 " not in head.split(b"\r\n")[0]:
            raise ConnectionError(head.split(b"\r\n")[0].decode())

    def send(self, text: str) -> None:
        payload = text.encode()
        mask = os.urandom(4)
        length = len(payload)
        header = bytes([0x81])
        header += bytes([0x80 | length]) if length < 126 else bytes([0x80 | 126]) + struct.pack(">H", length)
        self.sock.sendall(header + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))

    def _need(self, count: int) -> bytes:
        while len(self.buffer) < count:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionError("closed")
            self.buffer += chunk
        data, self.buffer = self.buffer[:count], self.buffer[count:]
        return data

    def receive(self) -> str:
        first, second = self._need(2)
        length = second & 0x7F
        if length == 126:
            length = struct.unpack(">H", self._need(2))[0]
        elif length == 127:
            length = struct.unpack(">Q", self._need(8))[0]
        payload = self._need(length)
        return payload.decode(errors="replace") if first & 0x0F == 1 else ""

    def close(self) -> None:
        self.sock.close()


def run_command(link, text: str, limit_s: float = 60.0) -> str:
    """Sends one line and reads replies until the closing `ok` (or an error line) arrives."""
    link.send(text + "\n")
    begin, got = time.monotonic(), ""
    while time.monotonic() - begin < limit_s:
        got += link.receive()
        if got.rstrip().endswith("ok") or "error" in got.lower() or "!!" in got:
            break
    return got.strip()


def first_position(state: dict) -> float:
    """The joint that moves for an X jog; the template's joint order is not the axis order, so it is found at the first jog."""
    return state["machine"]["joint_values"][JOG_JOINT[0]]


JOG_JOINT = [0]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--bench", type=Path, required=True)
    parser.add_argument("--firmware", type=Path, default=ROOT / "out/firmware/smoothie-bench-firmware")
    parser.add_argument("--template", default="mill_3axis_300")
    parser.add_argument("--idle-seconds", type=float, default=20)
    parser.add_argument("--rounds", type=int, default=15)
    parser.add_argument("--label", default="run")
    parser.add_argument("--timeout", type=float, default=400)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--probe-firmware", action="store_true", help="also count the idle firmware's system calls and sample its hot functions (needs strace and perf)")
    options = parser.parse_args()

    folder = Path(tempfile.mkdtemp(prefix="bench-latency-", dir="/media/arthur/tmp"))
    api_port, base = free_port(), None
    for _ in range(100):
        candidate = random.randrange(20000, 30000, 16)
        probes = []
        try:
            for port in range(candidate, candidate + 16):
                probes.append(socket.socket())
                probes[-1].bind(("127.0.0.1", port))
            base = candidate
            break
        except OSError:
            continue
        finally:
            for held in probes:
                held.close()
    api = f"http://127.0.0.1:{api_port}/api/v1"
    log = open(folder / "server.log", "wb")
    server = subprocess.Popen(
        [str(options.bench), "--port", str(api_port), "--data-dir", str(folder / "data"), "--render", "off",
         "--board-port-base", str(base), "--allow-unpinned-firmware", "--firmware", str(options.firmware)],
        stdout=log, stderr=subprocess.STDOUT, start_new_session=True,
    )
    results: dict = {"label": options.label, "bench": str(options.bench), "template": options.template, "load_average": os.getloadavg()[0]}
    try:
        for _ in range(600):
            if server.poll() is not None:
                raise RuntimeError(f"the server exited with {server.returncode}: " + (folder / "server.log").read_text(errors="replace")[-600:])
            try:
                urllib.request.urlopen(api + "/health", timeout=2)
                break
            except OSError:
                time.sleep(0.5)
        else:
            raise RuntimeError("the server did not answer in 5 minutes: " + (folder / "server.log").read_text(errors="replace")[-600:])
        machine = call(api, "POST", "/machines/from_template", {"template_id": options.template, "name": "latency bench", "id": "latbench"})
        board = next(item for item in call(api, "GET", "/boards")["items"] if item["definition"]["machine_id"] == "latbench")
        board_id = board["definition"]["board_id"]
        ws_port = next(r["host_port"] for r in board["definition"]["ports"]["redirects"] if r["name"] == "ws")
        started = time.monotonic()
        call(api, "POST", f"/boards/{board_id}/start", {})
        session = call(api, "POST", "/sessions", {"kind": "live", "machine_id": "latbench"})["id"]
        emit("progress", step="board started", session=session, ws_port=ws_port)

        # Boot: wall time until the board accepts a WebSocket and answers its first command.
        link = None
        while time.monotonic() - started < options.timeout:
            try:
                link = Socket(ws_port, "/command", 120)
                break
            except OSError:
                time.sleep(0.25)
        if link is None:
            raise RuntimeError("the board never accepted a WebSocket")
        results["ws_accept_s"] = round(time.monotonic() - started, 2)
        link.send("version\n")
        link.receive()
        results["first_reply_s"] = round(time.monotonic() - started, 2)
        emit("result", metric="boot", ws_accept_s=results["ws_accept_s"], first_reply_s=results["first_reply_s"])

        # Round trip of a trivial command.
        trips = []
        for _ in range(options.rounds):
            begin = time.monotonic()
            link.send("version\n")
            link.receive()
            trips.append((time.monotonic() - begin) * 1000)
        results["rtt_ms"] = {"median": round(statistics.median(trips), 1), "p95": round(sorted(trips)[int(len(trips) * 0.95) - 1], 1), "max": round(max(trips), 1)}
        emit("result", metric="command round trip", **results["rtt_ms"])

        # Jog: time from sending a move until the machine model shows motion, and until it arrives.
        emit("progress", step="set origin", reply=run_command(link, "G92 X0 Y0 Z0")[-80:])
        emit("progress", step="relative mode", reply=run_command(link, "G91")[-80:])
        reactions, arrivals, m400_ms, m400_sim_ms, reaction_sim_ms = [], [], [], [], []
        # The joint that an X jog moves is found with a first jog and its return.
        before_joints = call(api, "GET", f"/sessions/{session}/state")["machine"]["joint_values"]
        run_command(link, "G0 X5 F3000")
        run_command(link, "M400", 120)
        moved = call(api, "GET", f"/sessions/{session}/state")["machine"]["joint_values"]
        JOG_JOINT[0] = max(range(len(moved)), key=lambda k: abs(moved[k] - before_joints[k]))
        run_command(link, "G0 X-5 F3000")
        run_command(link, "M400", 120)
        for round_index in range(max(3, options.rounds // 3)):
            state_before = call(api, "GET", f"/sessions/{session}/state")
            before = first_position(state_before)
            sim_before = state_before.get("sim_time_us")
            begin = time.monotonic()
            reply = run_command(link, "G0 X5 F3000")
            sent_at = time.monotonic()
            moved_at, arrived, sim_moved = None, None, None
            while time.monotonic() - begin < 15:
                polled = call(api, "GET", f"/sessions/{session}/state")
                now = first_position(polled)
                if moved_at is None and abs(now - before) > 0.05:
                    moved_at = time.monotonic()
                    sim_moved = polled.get("sim_time_us")
                if abs(now - (before + 5.0)) < 0.05:
                    arrived = time.monotonic()
                    break
            if round_index == 0:
                emit("progress", step="jog position", before=before, last_seen=now, moved_seen=moved_at is not None, arrived_seen=arrived is not None)
            run_command(link, "M400", 120)
            m400_ms.append((time.monotonic() - begin) * 1000)
            state_after = call(api, "GET", f"/sessions/{session}/state")
            if sim_before is not None and state_after.get("sim_time_us") is not None:
                m400_sim_ms.append((state_after["sim_time_us"] - sim_before) / 1000)
            if round_index == 0:
                emit("progress", step="first jog", reply=reply[-60:], ok_ms=round((sent_at - begin) * 1000, 1), joint=JOG_JOINT[0], counters=state_after.get("counters"))
            if moved_at is not None:
                reactions.append((moved_at - begin) * 1000)
                if sim_before is not None and sim_moved is not None:
                    reaction_sim_ms.append((sim_moved - sim_before) / 1000)
            arrivals.append(((arrived or time.monotonic()) - begin) * 1000)
            run_command(link, "G0 X-5 F3000")
            run_command(link, "M400", 120)
        results["jog_reaction_ms"] = {"sim_median": round(statistics.median(reaction_sim_ms), 1) if reaction_sim_ms else None, "median": round(statistics.median(reactions), 1) if reactions else None, "max": round(max(reactions), 1) if reactions else None}
        results["jog_5mm_ms"] = {"median": round(statistics.median(arrivals), 1), "max": round(max(arrivals), 1)}
        results["jog_m400_ms"] = {"median": round(statistics.median(m400_ms), 1), "max": round(max(m400_ms), 1), "sim_median": round(statistics.median(m400_sim_ms), 1) if m400_sim_ms else None}
        emit("result", metric="jog 5 mm at F3000 until M400 returns (ideal: 100 ms of motion)", **results["jog_m400_ms"])
        emit("result", metric="jog 5 mm at F3000 (ideal: 100 ms of motion)", reaction=results["jog_reaction_ms"], arrival=results["jog_5mm_ms"])
        link.close()

        # Idle cost: CPU of every process for a quiet board, and how fast simulated time runs against the wall clock.
        before_cpu = process_tree_cpu(server.pid)
        before_state = call(api, "GET", f"/sessions/{session}/state")
        wall_begin = time.monotonic()
        time.sleep(options.idle_seconds)
        wall = time.monotonic() - wall_begin
        after_cpu = process_tree_cpu(server.pid)
        after_state = call(api, "GET", f"/sessions/{session}/state")
        sim_seconds = (after_state["sim_time_us"] - before_state["sim_time_us"]) / 1e6
        results["idle"] = {
            "wall_s": round(wall, 1),
            "sim_s": round(sim_seconds, 2),
            "sim_per_wall": round(sim_seconds / wall, 3),
            "cpu_s_per_sim_s": {kind: round((after_cpu[kind] - before_cpu.get(kind, 0.0)) / max(sim_seconds, 1e-9), 4) for kind in after_cpu},
            "grants_per_sim_s": round((after_state["counters"]["grants"] - before_state["counters"]["grants"]) / max(sim_seconds, 1e-9), 1),
            "events_per_sim_s": round((after_state["counters"]["events"] - before_state["counters"]["events"]) / max(sim_seconds, 1e-9), 1),
            "batches_per_sim_s": round((after_state["counters"]["batches"] - before_state["counters"]["batches"]) / max(sim_seconds, 1e-9), 1),
        }
        emit("result", metric="idle board", **results["idle"])
        if options.probe_firmware:
            firmware = next((pid for pid in descendants(server.pid) if "firmware" in process_name(pid)), None)
            if firmware is not None:
                def thread_cpu() -> dict[str, float]:
                    found = {}
                    for task in Path(f"/proc/{firmware}/task").iterdir():
                        try:
                            fields = (task / "stat").read_text().rsplit(")", 1)[1].split()
                            found[f"{task.name}:{(task / 'comm').read_text().strip()}"] = (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
                        except OSError:
                            pass
                    return found
                first = thread_cpu()
                time.sleep(8)
                second = thread_cpu()
                spent = sorted(((second[k] - first.get(k, 0.0)) / 8 for k in second), reverse=True)
                names = sorted(second, key=lambda k: -(second[k] - first.get(k, 0.0)))
                emit("result", metric="firmware CPU per thread (cpu-s per wall-s, 8 s)", top=[[names[i], round(spent[i], 3)] for i in range(min(8, len(names)))])
        emit("summary", **results)
        if options.out:
            options.out.write_text(json.dumps(results, indent=2) + "\n")
        return 0
    except Exception as error:  # noqa: BLE001 - reported as JSON, exit code 1
        emit("error", message=str(error))
        return 1
    finally:
        try:
            os.killpg(server.pid, signal.SIGTERM)
        except OSError:
            pass
        try:
            server.wait(timeout=20)
        except subprocess.TimeoutExpired:
            os.killpg(server.pid, signal.SIGKILL)
        log.close()
        shutil.rmtree(folder, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
