import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BENCH = ROOT.parent
FIRMWARE = Path(os.environ['SMOOTHIE_V2_FIRMWARE'])
PORT = Path(os.environ['FREERTOS_POSIX_PORT'])
CONFIG = Path(os.environ.get('SMOOTHIE_HOST_FREERTOS_CONFIG', ROOT / 'host/FreeRTOSConfig.base.h'))
TOOL = ROOT / 'tools/stage_v2_build.py'


class BuildStaging(unittest.TestCase):
    def command(self, output, port=PORT):
        return subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                               '--bench-root', str(BENCH), '--port', str(port), '--config', str(CONFIG),
                               '--output', str(output)], capture_output=True, text=True)

    def test_assembles_firmware_and_checked_runtime_without_mutating_inputs(self):
        original = (FIRMWARE / 'src/main.cpp').read_bytes()
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'build'
            result = self.command(output)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'manifest.json').read_text())
            self.assertIn('firmware/src/main.cpp', manifest['files'])
            revision = subprocess.run(['git', '-C', str(FIRMWARE), 'rev-parse', 'HEAD'],
                                      capture_output=True, text=True, check=False)
            expected = revision.stdout.strip() if revision.returncode == 0 else None
            self.assertEqual(manifest['revisions']['firmware'], expected)
            self.assertIn('smoothie-sim/sim/v2/v2_step_timer.cpp', manifest['files'])
            shared = ROOT / 'shared'
            for name in ('include/smoothie/v2/thermal_runtime.h',
                         'src/v2/thermal_runtime.cpp', 'src/models/thermal_model.cpp'):
                self.assertEqual((output / 'smoothie-sim/shared' / name).read_bytes(), (shared / name).read_bytes())
                directory, relative = name.split('/', 1)
                self.assertIn(relative, manifest['shared_inputs'][directory])
            self.assertEqual((output / 'smoothie-sim/Makefile.v2').read_bytes(),
                             (ROOT / 'host/Makefile.v2').read_bytes())
            self.assertEqual((output / 'pool/MemoryPool.h').read_bytes(),
                             (output / 'firmware/src/libs/MemoryPool.h').read_bytes())
            self.assertEqual((FIRMWARE / 'src/main.cpp').read_bytes(), original)
            self.assertEqual((output / 'licenses/simulator-LICENSE').read_bytes(), (ROOT / 'shared/licenses/smoothie-sim-LICENSE').read_bytes())
            self.assertEqual((output / 'licenses/firmware-LICENSE').read_bytes(), (FIRMWARE.parent / 'LICENSE').read_bytes())
            self.assertEqual((output / 'licenses/simulator-acknowledgements.md').read_bytes(),
                             (ROOT / 'shared/licenses/smoothie-sim-documentation_acknowledgements.md').read_bytes())

    def test_default_host_configuration_enables_firmware_scheduler_features(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'build'
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--bench-root', str(BENCH), '--port', str(PORT),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            config = (output / 'host-rtos/kernel/include/FreeRTOSConfig.h').read_text()
            self.assertIn('#define configUSE_TRACE_FACILITY 1', config)
            self.assertIn('#define INCLUDE_eTaskGetState 1', config)

    def test_wrong_port_does_not_publish_partial_build(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            port = root / 'port'
            port.mkdir()
            output = root / 'build'
            self.assertNotEqual(self.command(output, port).returncode, 0)
            self.assertFalse(output.exists())
