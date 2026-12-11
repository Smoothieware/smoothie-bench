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
SOURCE = Path(os.environ['SMOOTHIE_V2_FIRMWARE']) / 'src/CommandShell.cpp'
TOOL = ROOT / 'tools/stage_v2_command_safety.py'


class SafetyStaging(unittest.TestCase):
    def test_refuses_unknown_firmware_and_existing_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            source.mkdir()
            (source / SOURCE.name).write_text('unsupported firmware')
            output = root / 'output'
            command = [sys.executable, str(TOOL), '--source', str(source), '--output', str(output)]
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            self.assertFalse(output.exists())
            shutil.copyfile(SOURCE, source / SOURCE.name)
            output.mkdir()
            (output / 'keep').write_text('unchanged')
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            self.assertEqual((output / 'keep').read_text(), 'unchanged')

    def test_stages_without_mutating_source(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            source.mkdir()
            shutil.copyfile(SOURCE, source / SOURCE.name)
            before = (source / SOURCE.name).read_bytes()
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                '--output', str(root / 'output')], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            staged = (root / 'output/CommandShell.cpp').read_text()
            self.assertEqual(staged.count('v2_sd_fopen('), 4)
            self.assertEqual(staged.count('v2_sd_remove('), 3)
            self.assertEqual(staged.count('v2_sd_rename('), 3)
            self.assertIn('static_cast<unsigned long>(finfo.fsize)', staged)
            self.assertIn('static_cast<unsigned long>(p1) * fs->csize * 512', staged)
            self.assertEqual((source / SOURCE.name).read_bytes(), before)
            self.assertEqual(json.loads((root / 'output/inputs.json').read_text())['firmware'],
                             hashlib.sha256(before).hexdigest())


if __name__ == '__main__':
    unittest.main()
