"""Public conversion entry point using synthetic local input."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class CommandTests(unittest.TestCase):
    def test_pipe_and_import(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            command = [sys.executable, '-B', str(Path(__file__).with_name('cad.py'))]
            pose = dict(type='pose', machine='tiny', frames={'frame': {}},
                        links={'frame': [{'shape': {'sphere': {'radius': 1}}}]})
            run = subprocess.run([*command, 'build', str(root / 'build')], input=json.dumps(pose),
                                 text=True, capture_output=True, check=False)
            self.assertEqual(run.returncode, 0, run.stderr)
            step = Path(json.loads(run.stdout)['path']) / 'assembly.step'
            result = subprocess.run([*command, 'import', str(step), str(root / 'imported')],
                                    text=True, capture_output=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual((Path(json.loads(result.stdout)['path']) / 'assembly.step').read_bytes(),
                             step.read_bytes())

    def test_mixed_preserves_source(self):
        import hashlib
        from worker import generate
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            generate({'part': [{'shape': {'box': {'size': [10, 4, 2]}}}]}, {'part': {}}, root / 'fixture')
            data = (root / 'fixture/assembly.step').read_bytes()
            pin = hashlib.sha256(data).hexdigest()
            (root / 'models').mkdir()
            path = root / 'models' / (pin + '.step')
            path.write_bytes(data)
            recipe = root / 'geometry.toml'
            recipe.write_text(f'''schema_version=1
[[parts]]
id="original"
operation="import_step"
sha256="{pin}"
[[parts]]
id="rail"
operation="box"
size=[100, 4, 3]
[[occurrences]]
id="slider"
part="original"
link="slide"
translation=[0,0,3]
[[occurrences]]
id="support"
part="rail"
link="frame"
''')
            command = [sys.executable, '-B', str(Path(__file__).with_name('cad.py')), 'recipe', str(recipe)]
            def run(dest):
                return subprocess.run([*command, str(dest)], capture_output=True, text=True)
            out = root / 'mixed'
            result = run(out)
            self.assertEqual(result.returncode, 0, result.stdout)
            self.assertEqual(json.loads(result.stdout)['occurrences'], 2)
            self.assertEqual((out / 'models' / path.name).read_bytes(), data)
            self.assertEqual(path.read_bytes(), data)
            self.assertNotEqual((out / 'assembly.step').read_bytes(), data)
            path.write_bytes(b'changed')
            self.assertNotEqual(run(root / 'bad').returncode, 0)
            self.assertFalse((root / 'bad').exists())
            self.assertEqual((out / 'models' / path.name).read_bytes(), data)
