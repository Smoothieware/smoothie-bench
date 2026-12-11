"""Exercise player reset in an instrumented firmware build with a local frame fixture."""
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
boot_enabled = os.environ.get('SMOOTHIE_TEST_BOOT') == '1'
card = Path('output/player-play-replace-boot-card' if boot_enabled else 'output/player-play-replace-card')
card.mkdir(parents=True, exist_ok=False)
(card / 'config.ini').write_text(
    ('[player]\non_boot_gcode_enable = true\n' if boot_enabled else '[player]\non_boot_gcode_enable = false\n') +
    '[motion control]\narm_solution = cartesian\ndefault_acceleration = 100\n'
    '[actuator]\nalpha.driver = external\nalpha.step_pin = PA0\nalpha.dir_pin = PA1\nalpha.steps_per_mm = 80\n'
    'beta.driver = external\nbeta.step_pin = PB0\nbeta.dir_pin = PB1\nbeta.steps_per_mm = 80\n'
    'gamma.driver = external\ngamma.step_pin = PC0\ngamma.dir_pin = PC1\ngamma.steps_per_mm = 80\n')
(card / 'test.gcode').write_text('G1 X1 F600\n')
(card / 'second.gcode').write_text('G1 X2 F600\n')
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
    marker = b'PLAYER PLAY REPLACE TEST PASSED: replacement waits and its file executes'
    while time.monotonic() < deadline and marker not in data and len(data) < 1024 * 1024:
        if process.poll() is not None:
            break
        ready, _, _ = select.select([master], [], [], 0.5)
        if ready:
            try:
                data.extend(os.read(master, 4096))
            except OSError:
                break
    if marker not in data or b'PLAYER PLAY REPLACE TEST FAILED:' in data:
        raise SystemExit(f'configured firmware did not start cleanly; exit={process.poll()} output={bytes(data)!r}')
    print('Player file replacement test passed.')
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
