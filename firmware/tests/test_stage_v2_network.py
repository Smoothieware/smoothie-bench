import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

TOOL = Path(__file__).resolve().parents[1] / 'tools/stage_v2_network.py'
NETWORK = Path(os.environ['SMOOTHIE_V2_SRC']) / 'modules/utils/network/Network.cpp'


class NetworkStaging(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.source = self.root / 'source'
        self.source.mkdir()
        shutil.copyfile(NETWORK, self.source / 'Network.cpp')

    def stage(self, output):
        return subprocess.run([sys.executable, str(TOOL), '--source', str(self.source), '--output', str(output)],
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, check=False)

    def test_stages_without_modifying_input_and_records_its_digest(self):
        original = (self.source / 'Network.cpp').read_bytes()
        result = self.stage(self.root / 'output')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.source / 'Network.cpp').read_bytes(), original)
        manifest = json.loads((self.root / 'output/inputs.json').read_text())
        self.assertEqual(manifest['firmware'], hashlib.sha256(original).hexdigest())

    def test_rejects_changed_network_initialization_without_creating_output(self):
        path = self.source / 'Network.cpp'
        path.write_text(path.read_text().replace('FreeRTOS_IPInit( ucIPAddress', 'CHANGED_IPInit( ucIPAddress'))
        self.assertNotEqual(self.stage(self.root / 'output').returncode, 0)
        self.assertFalse((self.root / 'output').exists())

    def test_does_not_overwrite_source_or_existing_output(self):
        self.assertNotEqual(self.stage(self.source / 'nested').returncode, 0)
        occupied = self.root / 'occupied'
        occupied.mkdir()
        (occupied / 'keep').write_text('unchanged')
        self.assertNotEqual(self.stage(occupied).returncode, 0)
        self.assertEqual((occupied / 'keep').read_text(), 'unchanged')

    def test_rejects_output_elsewhere_in_firmware_checkout(self):
        firmware = self.root / 'Firmware'
        source = firmware / 'src/modules/utils/network'
        source.mkdir(parents=True)
        shutil.copyfile(self.source / 'Network.cpp', source / 'Network.cpp')
        self.source = source
        output = firmware / 'host-output'
        self.assertNotEqual(self.stage(output).returncode, 0)
        self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
