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
SOURCE = Path(os.environ['SMOOTHIE_V2_FIRMWARE']) / 'src/modules/utils/network/Shell.cpp'
TOOL = ROOT / 'tools/stage_v2_shell_lifetime.py'


class ShellLifetimeStaging(unittest.TestCase):
    def test_stages_order_and_rejects_unknown_close_sequence(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            source.mkdir()
            shutil.copyfile(SOURCE, source / 'Shell.cpp')
            before = (source / 'Shell.cpp').read_bytes()
            output = root / 'output'
            command = [sys.executable, str(TOOL), '--source', str(source), '--output', str(output)]
            result = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            staged = (output / 'Shell.cpp').read_bytes()
            self.assertLess(staged.index(b'p_shell->os->retire()'),
                            staged.index(b'FreeRTOS_closesocket(p_shell->socket)'))
            self.assertNotIn(b'os_garbage_collector', staged)
            self.assertEqual((source / 'Shell.cpp').read_bytes(), before)
            manifest = json.loads((output / 'inputs.json').read_text())
            self.assertEqual(manifest['firmware'], hashlib.sha256(before).hexdigest())
            altered = before.replace(b'p_shell->os->set_closed();', b'p_shell->os->unknown_close();')
            self.assertNotEqual(altered, before)
            (source / 'Shell.cpp').write_bytes(altered)
            bad_output = root / 'bad-output'
            command[-1] = str(bad_output)
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            self.assertFalse(bad_output.exists())


if __name__ == '__main__':
    unittest.main()
