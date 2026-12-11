import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
SOURCE = Path(os.environ['SMOOTHIE_V2_FIRMWARE']) / 'src/libs'
TOOL = ROOT / 'tools/stage_v2_memory_pool.py'


class MemoryPoolStaging(unittest.TestCase):
    def test_records_inputs_and_preserves_firmware(self):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'pool'
            before = {name: (SOURCE / name).read_bytes() for name in ('MemoryPool.cpp', 'MemoryPool.h')}
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(SOURCE),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'inputs.json').read_text())
            for name, raw in before.items():
                self.assertEqual((SOURCE / name).read_bytes(), raw)
                self.assertEqual(manifest['firmware'][name], hashlib.sha256(raw).hexdigest())

    def test_rejects_changed_input_and_checkout_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'Firmware/src/libs'
            source.mkdir(parents=True)
            for name in ('MemoryPool.cpp', 'MemoryPool.h'):
                shutil.copyfile(SOURCE / name, source / name)
            output = root / 'Firmware/output'
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                     '--output', str(output)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())
            (source / 'MemoryPool.cpp').write_text('incompatible')
            output = root / 'outside'
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                     '--output', str(output)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
