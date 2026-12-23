"""Test the Makera browser console on both host firmware builds using isolated cards and sockets."""
import argparse
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile


def send_text(sock, command):
    data = command.encode()
    mask = os.urandom(4)
    masked = bytes(b ^ mask[i % 4] for i, b in enumerate(data))
    sock.sendall(bytes((0x81, 128 + len(data))) + mask + masked)


def receive(stream, expected):
    result = b""
    for _ in range(100):
        header = stream.read(2)
        assert len(header) == 2 and header[0] == 0x81, header
        length = header[1]
        if length == 126:
            length = int.from_bytes(stream.read(2), "big")
        result += stream.read(length)
        if expected in result:
            return
    raise AssertionError(result[-1024:])


def run(root, model):
    family = "carvera" if model <= 2 else "z1"
    binary = Path(__file__).resolve().parents[2] / "out/firmware" / f"smoothie-bench-makera-{family}"
    with tempfile.TemporaryDirectory(dir=root) as card, socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        fd = listener.fileno()
        address = listener.getsockname()
        board = subprocess.Popen([binary, f"--sd={card}", f"--model={model}", f"--listen-fd={fd}"],
                                 pass_fds=(fd,))
        try:
            with socket.create_connection(address, 90) as sock:
                sock.sendall(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
                with sock.makefile("rb") as stream:
                    response = stream.read()
                    assert b"200 OK" in response and b"Makera 2.3.1c" in response, response
            with socket.create_connection(address, 90) as sock, sock.makefile("rb") as stream:
                sock.sendall(b"GET /command HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n"
                             b"Connection: Upgrade\r\nSec-WebSocket-Version: 13\r\n")
                sock.sendall(b"Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n")
                assert b"101 " in stream.readline()
                headers = []
                while (line := stream.readline()) not in (b"", b"\r\n"):
                    headers.append(line)
                assert b"Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n" in headers
                send_text(sock, "?")
                receive(stream, b"<")
                send_text(sock, "version\n")
                receive(stream, b"version = 2.3.1c")
        finally:
            board.terminate()
            board.wait()
    print(json.dumps({"type": "result", "model": model, "http": True, "websocket": True}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    for model in range(1, 5):
        run(args.scratch, model)
