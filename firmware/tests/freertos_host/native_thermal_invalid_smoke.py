"""Verify malformed synthetic heater configuration fails actual firmware startup."""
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
card = Path('output/invalid-thermal-card')
card.mkdir(parents=True, exist_ok=False)
(card / 'config.ini').write_text(
    '[motion control]\narm_solution = cartesian\ndefault_acceleration = 100\n'
    '[actuator]\nalpha.driver = external\nalpha.step_pin = PA0\nalpha.dir_pin = PA1\nalpha.steps_per_mm = 80\n'
    'beta.driver = external\nbeta.step_pin = PB0\nbeta.dir_pin = PB1\nbeta.steps_per_mm = 80\n'
    'gamma.driver = external\ngamma.step_pin = PC0\ngamma.dir_pin = PC1\ngamma.steps_per_mm = 80\n'
    '[temperature control]\nhotend.enable = true\nhotend.heater_pin = PD0\nhotend.thermistor_pin = ADC1_0\n'
    '[simulated thermal]\nhotend.heater_pin = PD0\nhotend.sensor_channel = ADC1_0\n')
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
    markers = (b'ERROR: invalid simulated thermal binding:', b'ERROR: Configure failed')
    while time.monotonic() < deadline and not all(marker in data for marker in markers) and len(data) < 1024 * 1024:
        if process.poll() is not None:
            break
        ready, _, _ = select.select([master], [], [], 0.5)
        if ready:
            try:
                data.extend(os.read(master, 4096))
            except OSError:
                break
    if not all(marker in data for marker in markers) or b'synthetic thermal feedback enabled' in data:
        raise SystemExit(f'firmware did not reject malformed heater configuration: {bytes(data)!r}')
    print('Firmware rejected malformed synthetic heater configuration.')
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
