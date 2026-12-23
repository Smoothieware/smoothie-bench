"""Measure application and first probe read separately on an isolated Fast board."""
import argparse
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import socket
import struct
import subprocess
import tempfile
import time

from websockets.sync.client import connect

CONFIG = """[motion control]
arm_solution = cartesian
[actuator]
alpha.steps_per_mm = 80
beta.steps_per_mm = 80
gamma.steps_per_mm = 80
[zprobe]
enable = true
probe_pin = PG2
"""
HEADER = struct.Struct('<BBBBIQ')
PIN = 98  # PG2


def record(kind, index, stamp, payload):
    return HEADER.pack(kind, index, 1, 0, len(payload), stamp) + payload


def advance(sock, limit, controls=b'', counts=None):
    sock.sendall(controls + record(12, 2, 0, struct.pack('<Q', limit)))
    result = []
    deadline = time.monotonic() + 10
    held = False
    while not held:
        sock.settimeout(max(0.01, deadline - time.monotonic()))
        packet = sock.recv(65536)
        if not packet or time.monotonic() > deadline:
            raise RuntimeError('missing pace response')
        while packet:
            kind, pin, _, _, size, stamp = HEADER.unpack_from(packet)
            data, packet = packet[16:16+size], packet[16+size:]
            if counts is not None:
                counts[kind] += 1
            if kind == 12 and stamp >= limit and data[8]:
                held = True
            if kind == 11 and pin == PIN:
                level, read, command, requested, observed = struct.unpack('<BBQQQ', data)
                result.append(dict(level=level, read=read, command=command,
                                   requested=requested, observed=observed))
    return result


@contextmanager
def isolated_board(binary, folder, config, output=subprocess.DEVNULL):
    (folder / 'config.ini').write_text(config)
    host, child = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    with host, child, socket.socket() as listener:
        listener.bind(('127.0.0.1', 0))
        listener.listen()
        args = [binary, f'--sd={folder}', f'--listen-fd={listener.fileno()}',
                f'--bench-fd={child.fileno()}', '--bench-pace']
        with subprocess.Popen(args, pass_fds=(child.fileno(), listener.fileno()), cwd=folder, stdout=output) as board:
            try:
                child.close()
                advance(host, 1_000_000)
                with connect(f'ws://127.0.0.1:{listener.getsockname()[1]}/command',
                             compression=None, close_timeout=1) as console:
                    yield host, console
            finally:
                board.terminate()
                try:
                    board.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    board.kill()
                    board.wait()


def measure(binary, folder):
    with isolated_board(binary, folder, CONFIG) as (host, console):
        early = advance(host, 2_000_000, record(11, PIN, 1_000_000, bytes([1])))
        console.send('G38.2 Z-6 F180\n')
        reply = console.recv(timeout=5)
        late = advance(host, 3_000_000)
        return early, late, reply


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('scratch', type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        early, late, reply = measure(args.binary.resolve(), Path(root))
    print(json.dumps(dict(type='result', sha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                          before_command=early, after_command=late, reply=reply)))
    assert 'triggered before move' in reply
    assert early == [dict(level=1, read=0, command=1, requested=1000000, observed=1000000)]
    assert late == [dict(level=1, read=1, command=1, requested=1000000, observed=2000000)]
