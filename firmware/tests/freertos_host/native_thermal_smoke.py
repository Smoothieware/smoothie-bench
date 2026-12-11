"""Exercise test-only motion and heater feedback using a local frame fixture."""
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
    'gamma.step_pin = PC0\ngamma.dir_pin = PC1\ngamma.steps_per_mm = 80\n'
    '[temperature control]\nhotend.enable = true\nhotend.heater_pin = PD0\nhotend.thermistor_pin = ADC1_0\n'
    + ('[simulated thermal]\nhotend.heater_pin = PD0\nhotend.sensor_channel = ADC1_0\n'
       'hotend.active_level = true\nhotend.ambient_c = 25\nhotend.time_constant_seconds = 10\n'
       'hotend.full_power_rise_c = 100\nhotend.initial_c = 25\nhotend.reference_ohms = 100000\n'
       'hotend.reference_c = 25\nhotend.beta_kelvin = 4066\nhotend.parallel_ohms = 0\n'
       'hotend.pullup_ohms = 4700\n' if '--configured' in sys.argv[2:] else ''))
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
    markers = (b'THERMAL TEST PASSED: firmware observed synthetic heating',
               b'MOTION TEST PASSED: 80 step and unstep edges')
    while time.monotonic() < deadline and not all(marker in data for marker in markers) and b'THERMAL TEST FAILED' not in data and b'MOTION TEST FAILED' not in data and len(data) < 1024 * 1024:
        if process.poll() is not None:
            break
        ready, _, _ = select.select([master], [], [], 0.5)
        if ready:
            try:
                data.extend(os.read(master, 4096))
            except OSError:
                break
    if not all(marker in data for marker in markers) or b'ERROR:' in data:
        raise SystemExit(f'configured firmware did not start cleanly; exit={process.poll()} output={bytes(data)!r}')
    print('Configured firmware motion and synthetic heater feedback passed.')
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
