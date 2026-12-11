import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
TOOL = ROOT / 'tools/stage_v2_sim_pwm.py'
SIM = Path(os.environ.get('SMOOTHIE_SIM', '/home/arthur/dev/smoothieware/smoothie-sim'))


@unittest.skipUnless((SIM / 'sim/v2/hal/Pwm.h').is_file(), 'simulator PWM source unavailable')
class PwmStaging(unittest.TestCase):
    def test_stages_current_model_without_changing_source(self):
        source = SIM.parent / 'lib-smoothie/include/smoothie/v2/hal'
        original = (source / 'Pwm.h').read_bytes()
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'stage'
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                     '--output', str(output)], capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn('static bool post_config_setup()', (output / 'Pwm.h').read_text())
            self.assertEqual((source / 'Pwm.h').read_bytes(), original)
            self.assertNotEqual(subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                                '--output', str(output)], capture_output=True).returncode, 0)

    def test_rejects_changed_model_without_publishing_output(self):
        with tempfile.TemporaryDirectory() as temp:
            source = Path(temp) / 'source'
            source.mkdir()
            (source / 'Pwm.h').write_text('class Pwm { public: static bool post_config_setup(); };\n')
            output = Path(temp) / 'stage'
            result = subprocess.run([sys.executable, str(TOOL), '--source', str(source),
                                     '--output', str(output)], capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())


if __name__ == '__main__':
    unittest.main()
