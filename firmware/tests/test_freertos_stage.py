import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
FIRMWARE = Path(os.environ['SMOOTHIE_V2_FIRMWARE'])
PORT = Path(os.environ['FREERTOS_POSIX_PORT'])


class FreeRTOSStaging(unittest.TestCase):
    def test_volume_staging_records_inputs(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'stage'
            result = subprocess.run([sys.executable, str(ROOT / 'tests/freertos_host/stage_test.py'),
                '--rtos', str(FIRMWARE / 'RTOS'), '--port', str(PORT), '--volume',
                '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'inputs.json').read_text())
            for name in ('v2_sd_volume.cpp', 'v2_sd_volume.h', 'v2_fatfs_directory.cpp', 'v2_fatfs_enumeration.cpp', 'v2_fatfs_file.cpp', 'v2_sd_stdio.cpp', 'v2_sd_stdio.h', 'v2_sd_stream.cpp', 'v2_sd_stream.h', 'v2_fatfs_internal.h', 'sd_open.cpp', 'sd_open.h',
                         'v2_fatfs_paths.cpp', 'v2_fatfs_paths.h'):
                expected = hashlib.sha256((ROOT / 'host/storage' / name).read_bytes()).hexdigest()
                self.assertEqual(manifest[name], expected)
                self.assertEqual((output / name).read_bytes(), (ROOT / 'host/storage' / name).read_bytes())
            for name in ('ff.h', 'ffconf.h', 'integer.h'):
                expected = hashlib.sha256((FIRMWARE / 'Hal/sdmmc/fatfs' / name).read_bytes()).hexdigest()
                self.assertEqual(manifest['fatfs/' + name], expected)
            adapted = (output / 'fatfs/integer.h').read_text()
            self.assertIn('typedef int32_t', adapted)
            self.assertIn('typedef uint32_t', adapted)
            self.assertEqual(manifest['stage_v2_fatfs.py'], hashlib.sha256((ROOT / 'tools/stage_v2_fatfs.py').read_bytes()).hexdigest())
            for name in ('sd_volume_test.c', 'sd_stream_test.cpp', 'Makefile.volume'):
                self.assertIn('test_inputs/' + name, manifest)
                self.assertEqual((output / name).read_bytes(), (ROOT / 'tests/freertos_host' / name).read_bytes())

    def test_static_fallback_fixture_is_selected_explicitly(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'stage'
            result = subprocess.run([sys.executable, str(ROOT / 'tests/freertos_host/stage_test.py'),
                '--rtos', str(FIRMWARE / 'RTOS'), '--network', str(FIRMWARE / 'Hal/network'),
                '--port', str(PORT), '--output', str(output), '--static-fallback'], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            config = (output / 'network/include/FreeRTOSIPConfig.h').read_text()
            self.assertRegex(config, r'(?m)^#define\s+ipconfigUSE_DHCP_HOOK\s+1\b')

    def test_manifest_records_the_test_and_configuration_inputs(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'stage'
            result = subprocess.run([sys.executable, str(ROOT / 'tests/freertos_host/stage_test.py'),
                '--rtos', str(FIRMWARE / 'RTOS'), '--network', str(FIRMWARE / 'Hal/network'),
                '--port', str(PORT), '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'inputs.json').read_text())
            self.assertEqual(manifest['test_inputs/stage_v2_network_config.py'],
                hashlib.sha256((ROOT / 'tools/stage_v2_network_config.py').read_bytes()).hexdigest())
            self.assertEqual(manifest['test_inputs/v2_freertos_compat.py'],
                hashlib.sha256((ROOT / 'tools/v2_freertos_compat.py').read_bytes()).hexdigest())
            self.assertEqual(manifest['test_inputs/FreeRTOSConfig.h'],
                hashlib.sha256((ROOT / 'host/FreeRTOSConfig.base.h').read_bytes()).hexdigest())
            for name in ('kernel_test.c', 'network_test.c',
                         'network_start_test.cpp', 'Makefile', 'Makefile.network', 'stage_test.py'):
                self.assertEqual(manifest['test_inputs/' + name],
                    hashlib.sha256((ROOT / 'tests/freertos_host' / name).read_bytes()).hexdigest())


if __name__ == '__main__':
    unittest.main()
