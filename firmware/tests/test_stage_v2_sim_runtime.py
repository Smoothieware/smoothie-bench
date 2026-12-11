import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
SIM = Path(os.environ.get('SMOOTHIE_SIM', '/home/arthur/dev/smoothieware/smoothie-sim'))
TOOL = ROOT / 'tools/stage_v2_sim_runtime.py'


@unittest.skipUnless((SIM / 'sim/v2/hal/Adc.h').is_file(), 'simulator source unavailable')
class SimulatorRuntimeStaging(unittest.TestCase):
    def test_current_runtime_is_snapshotted_and_adapted_without_modifying_source(self):
        original = (SIM / 'sim/v2/hal/Adc.h').read_bytes()
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'runtime'
            result = subprocess.run([sys.executable, str(TOOL), '--simulator', str(SIM),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'manifest.json').read_text())
            for name in ('LICENSE', 'overlay/COPYING', 'overlay/LICENSE-NOTE.md'):
                self.assertEqual((output / name).read_bytes(), (SIM / name).read_bytes())
                self.assertEqual(manifest['inputs'][name], hashlib.sha256((SIM / name).read_bytes()).hexdigest())
            self.assertEqual(manifest['inputs']['sim/v2/hal/Adc.h'], hashlib.sha256(original).hexdigest())
            self.assertIn('static bool post_config_setup()', (output / 'sim/v2/hal/Adc.h').read_text())
            self.assertIn('static bool post_config_setup()', (output / 'sim/v2/hal/Pwm.h').read_text())
            self.assertEqual((output / 'sim/v2/v2_step_timer.cpp').read_bytes(),
                             (SIM.parent / 'lib-smoothie/src/v2/v2_step_timer.cpp').read_bytes())
            shared_feedback = SIM.parent / 'lib-smoothie/include/smoothie/v2/step_feedback.h'
            self.assertEqual((output / 'sim/v2/step_feedback.h').read_bytes(), shared_feedback.read_bytes())
            self.assertEqual(manifest['shared_inputs']['include/smoothie/v2/step_feedback.h'],
                             hashlib.sha256(shared_feedback.read_bytes()).hexdigest())
            for name in ('Adc.h', 'Pwm.h', 'Spi.h'):
                key = 'include/smoothie/v2/hal/' + name
                canonical = SIM.parent / 'lib-smoothie' / key
                self.assertEqual(manifest['shared_inputs'][key], hashlib.sha256(canonical.read_bytes()).hexdigest())
                if name == 'Spi.h':
                    self.assertEqual((output / 'sim/v2/hal/Spi.h').read_bytes(), canonical.read_bytes())
            self.assertEqual((SIM / 'sim/v2/hal/Adc.h').read_bytes(), original)

    def test_rejects_existing_nested_and_symlinked_inputs(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            occupied = root / 'occupied'
            occupied.mkdir()
            (occupied / 'keep').write_text('unchanged')
            result = subprocess.run([sys.executable, str(TOOL), '--simulator', str(SIM),
                                     '--output', str(occupied)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual((occupied / 'keep').read_text(), 'unchanged')
            source = root / 'source'
            (source / 'sim/v2/hal').mkdir(parents=True)
            (source / 'shim').mkdir()
            (source / 'overlay').mkdir()
            for name in ('LICENSE', 'overlay/COPYING', 'overlay/LICENSE-NOTE.md'):
                (source / name).write_bytes((SIM / name).read_bytes())
            (source / 'sim/v2/hal/Adc.h').symlink_to(SIM / 'sim/v2/hal/Adc.h')
            output = root / 'runtime'
            result = subprocess.run([sys.executable, str(TOOL), '--simulator', str(source),
                                     '--output', str(output)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())
            nested = source / 'nested'
            result = subprocess.run([sys.executable, str(TOOL), '--simulator', str(source),
                                     '--output', str(nested)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(nested.exists())

    def test_incompatible_model_does_not_publish_partial_output(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            (source / 'sim/v2/hal').mkdir(parents=True)
            (source / 'shim').mkdir()
            (source / 'overlay').mkdir()
            for name in ('LICENSE', 'overlay/COPYING', 'overlay/LICENSE-NOTE.md'):
                (source / name).write_bytes((SIM / name).read_bytes())
            (source / 'sim/v2/hal/Adc.h').write_text('incompatible\n')
            (source / 'sim/v2/hal/Pwm.h').write_text('class Pwm {\npublic:\n};\n')
            output = root / 'runtime'
            result = subprocess.run([sys.executable, str(TOOL), '--simulator', str(source),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
