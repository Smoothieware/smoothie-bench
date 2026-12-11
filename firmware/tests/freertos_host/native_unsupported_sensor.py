"""Verify firmware rejects an unsupported sensor using an isolated virtual card.

The socket pair is a local frame fixture, not a TAP device or DHCP server.
"""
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
invalid = subprocess.run([binary], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=15)
if invalid.returncode != 1:
    raise SystemExit(f'expected missing arguments to fail with 1, got {invalid.returncode}: {invalid.stdout!r}')

card = Path('output/unsupported-sensor-card')
card.mkdir(parents=True, exist_ok=False)
(card / 'config.ini').write_text('[motion control]\narm_solution = cartesian\n'
    '[actuator]\nalpha.step_pin = PA0\nalpha.dir_pin = PA1\n'
    'beta.step_pin = PB0\nbeta.dir_pin = PB1\n'
    'gamma.step_pin = PC0\ngamma.dir_pin = PC1\n'
    '[temperature control]\nhotend.enable = true\nhotend.heater_pin = PD0\n'
    'hotend.sensor = invalid_sensor\n')
sd_fd = os.open(card, os.O_RDONLY | os.O_DIRECTORY)
peer, device = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
device.setblocking(False)
master, slave = pty.openpty()
process = subprocess.Popen([binary, str(device.fileno()), '02:00:00:00:00:01', 'down', str(sd_fd)],
                           pass_fds=(device.fileno(), sd_fd), stdout=slave, stderr=slave,
                           start_new_session=True)
os.close(slave)
data = bytearray()
try:
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline and b'ERROR: configure-temperature: hotend sensor invalid_sensor is unsupported on the host' not in data:
        if process.poll() is not None:
            break
        ready, _, _ = select.select([master], [], [], 0.5)
        if ready:
            try:
                data.extend(os.read(master, 4096))
            except OSError:
                break
    if b'ERROR: configure-temperature: hotend sensor invalid_sensor is unsupported on the host' not in data:
        raise SystemExit(f'firmware did not reject the unsupported sensor; exit={process.poll()} output={bytes(data)!r}')
    print('Firmware rejected an unsupported temperature sensor with a local frame fixture.')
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
