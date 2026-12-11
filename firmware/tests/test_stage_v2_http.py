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
SOURCE = Path(os.environ['SMOOTHIE_V2_FIRMWARE']) / 'Hal/network/services/FreeRTOS_HTTP_server.c'


class HTTPStaging(unittest.TestCase):
    def test_rejects_unknown_layout_and_existing_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            source.mkdir()
            (source / SOURCE.name).write_text('unsupported firmware')
            output = root / 'out'
            command = [sys.executable, str(ROOT / 'tools/stage_v2_http.py'),
                       '--source', str(source), '--output', str(output)]
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            self.assertFalse(output.exists())
            shutil.copyfile(SOURCE, source / SOURCE.name)
            output.mkdir()
            (output / 'keep').write_text('unchanged')
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)
            self.assertEqual((output / 'keep').read_text(), 'unchanged')

    def test_staging_preserves_source_and_fingerprints_input(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            source.mkdir()
            shutil.copyfile(SOURCE, source / SOURCE.name)
            before = (source / SOURCE.name).read_bytes()
            result = subprocess.run([sys.executable, str(ROOT / 'tools/stage_v2_http.py'),
                '--source', str(source), '--output', str(root / 'out')], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((source / SOURCE.name).read_bytes(), before)
            manifest = json.loads((root / 'out/inputs.json').read_text())
            self.assertEqual(manifest['firmware'], hashlib.sha256(before).hexdigest())
            staged = (root / 'out/FreeRTOS_HTTP_server.c').read_bytes()
            self.assertLess(staged.index(b'delete_websocket_handler(pxClient);'),
                            staged.index(b'FreeRTOS_closesocket( pxClient->xSocket );'))
            altered = before.replace(b'delete_websocket_handler(pxClient);', b'unknown_websocket_cleanup(pxClient);')
            self.assertNotEqual(altered, before)
            (source / SOURCE.name).write_bytes(altered)
            rejected = subprocess.run([sys.executable, str(ROOT / 'tools/stage_v2_http.py'),
                '--source', str(source), '--output', str(root / 'bad-close')], capture_output=True)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertFalse((root / 'bad-close').exists())


if __name__ == '__main__':
    unittest.main()
