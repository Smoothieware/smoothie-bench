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
SOURCE = Path(os.environ['SMOOTHIE_V2_FIRMWARE']) / 'Hal/network/src/web_socket.cpp'


class WebSocketStaging(unittest.TestCase):
    def test_stages_without_mutating_input_and_rejects_changed_layout(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            source.mkdir()
            shutil.copyfile(SOURCE, source / SOURCE.name)
            original = (source / SOURCE.name).read_bytes()
            output = root / 'stage'
            command = [sys.executable, str(ROOT / 'tools/stage_v2_websocket.py'),
                       '--source', str(source), '--output', str(output)]
            result = subprocess.run(command, capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((source / SOURCE.name).read_bytes(), original)
            self.assertEqual(json.loads((output / 'inputs.json').read_text())['firmware'],
                             hashlib.sha256(original).hexdigest())
            self.assertIn(b'ws->os->retire()', (output / 'web_socket.cpp').read_bytes())
            altered = original.replace(b'delete ws->os;', b'unknown_stream_cleanup(ws->os);')
            self.assertNotEqual(altered, original)
            (source / SOURCE.name).write_bytes(altered)
            rejected = subprocess.run([sys.executable, str(ROOT / 'tools/stage_v2_websocket.py'),
                '--source', str(source), '--output', str(root / 'bad-close')], capture_output=True)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertFalse((root / 'bad-close').exists())
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            (source / SOURCE.name).write_text('unsupported')
            command[-1] = str(root / 'bad-stage')
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            self.assertFalse((root / 'bad-stage').exists())


if __name__ == '__main__':
    unittest.main()
