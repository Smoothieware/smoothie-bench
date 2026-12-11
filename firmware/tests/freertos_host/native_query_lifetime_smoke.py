"""Exercise queued firmware query ownership with a local frame fixture."""
import os
from pathlib import Path
import pty
import select
import signal
import socket
import subprocess
import sys
import time

binary = str(Path(sys.argv[1]).resolve())
card = Path('output/configured-card')
card.mkdir(parents=True, exist_ok=False)
(card / 'config.ini').write_text(
    '[motion control]\narm_solution = cartesian\ndefault_acceleration = 100\n'
    '[actuator]\nalpha.step_pin = PA0\nalpha.dir_pin = PA1\nalpha.steps_per_mm = 80\n'
    'beta.step_pin = PB0\nbeta.dir_pin = PB1\nbeta.steps_per_mm = 80\n'
    'gamma.step_pin = PC0\ngamma.dir_pin = PC1\ngamma.steps_per_mm = 80\n')
sd_fd = os.open(card, os.O_RDONLY | os.O_DIRECTORY)
peer, device = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
device.setblocking(False)
master, slave = pty.openpty()
process = subprocess.Popen([binary, str(device.fileno()), '02:00:00:00:00:02', 'down', str(sd_fd)],
                           pass_fds=(device.fileno(), sd_fd), stdout=slave, stderr=slave,
                           start_new_session=True)
os.close(slave)
data = bytearray()
try:
    deadline = time.monotonic() + 30
    marker = b'QUERY LIFETIME TEST PASSED: queued queries retain both streams'
    while time.monotonic() < deadline and marker not in data and b'QUERY LIFETIME TEST FAILED' not in data and len(data) < 1024 * 1024:
        if process.poll() is not None:
            break
        ready, _, _ = select.select([master], [], [], 0.5)
        if ready:
            try:
                data.extend(os.read(master, 4096))
            except OSError:
                break
    if marker not in data or b'ERROR:' in data:
        raise SystemExit(f'configured firmware did not start cleanly; exit={process.poll()} output={bytes(data)!r}')
    print('Configured firmware retained and released both query streams after output.')
finally:
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
    os.close(master)
    os.close(sd_fd)
    peer.close()
    device.close()
