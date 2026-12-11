import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
FIRMWARE = Path(os.environ['SMOOTHIE_V2_FIRMWARE'])
SOURCE_STAGER = Path(os.environ['SMOOTHIE_V2_SOURCE_STAGER'])
TOOL = ROOT / 'tools/stage_v2_firmware.py'


class FullFirmwareStaging(unittest.TestCase):
    def test_copies_complete_tree_and_tracks_dirty_source(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            shutil.copytree(FIRMWARE, source)
            original = (source / 'src/main.cpp').read_bytes()
            original_other = (source / 'src/robot/Robot.cpp').read_bytes()
            first = root / 'first'
            self.stage(source, first)
            self.assertEqual((source / 'src/main.cpp').read_bytes(), original)
            self.assertEqual((first / 'src/robot/Robot.cpp').read_bytes(), original_other)
            self.assertIn(b'v2_load_registered_modules', (first / 'src/main.cpp').read_bytes())
            first_manifest = json.loads((first / 'host-stage-manifest.json').read_text())
            (source / 'src/robot/Robot.cpp').write_bytes(original_other + b'\n// dirty input\n')
            second = root / 'second'
            self.stage(source, second)
            second_manifest = json.loads((second / 'host-stage-manifest.json').read_text())
            self.assertNotEqual(first_manifest['source_digest'], second_manifest['source_digest'])
            self.assertEqual((second / 'src/robot/Robot.cpp').read_bytes(), original_other + b'\n// dirty input\n')
            self.assertEqual((first / 'src/robot/Robot.cpp').read_bytes(), original_other)

    def test_records_instrumentation_before_host_overlays(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            patcher = root / 'patcher.py'
            patcher.write_text('import pathlib, sys\np = pathlib.Path(sys.argv[1]) / "robot/Robot.cpp"\np.write_bytes(p.read_bytes() + b"\\n// observed\\n")\n')
            output = root / 'output'
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--source-stager', str(SOURCE_STAGER),
                                     '--instrumentation-stager', str(patcher), '--output', str(output)],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            manifest = json.loads((output / 'host-stage-manifest.json').read_text())
            self.assertNotEqual(manifest['source_digest'], manifest['instrumented_digest'])
            self.assertTrue((output / 'src/robot/Robot.cpp').read_bytes().endswith(b'// observed\n'))
            self.assertIsNotNone(manifest['instrumentation_stager'])

    def test_preserves_instrumentation_in_host_adapted_file(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            patcher = root / 'patcher.py'
            patcher.write_text('import pathlib, sys\np = pathlib.Path(sys.argv[1]) / "modules/utils/player/Player.cpp"\np.write_bytes(p.read_bytes() + b"\\n// instrumentation sentinel\\n")\n')
            output = root / 'output'
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--source-stager', str(SOURCE_STAGER),
                                     '--instrumentation-stager', str(patcher), '--output', str(output)],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            staged = (output / 'src/modules/utils/player/Player.cpp').read_bytes()
            self.assertIn(b'v2_sd_fopen', staged)
            self.assertIn(b'// instrumentation sentinel', staged)

    def test_current_simulator_patches_compose_with_host_player(self):
        patcher = SOURCE_STAGER.with_name('stage_v2_patch.py')
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / 'output'
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--source-stager', str(SOURCE_STAGER),
                                     '--instrumentation-stager', str(patcher), '--output', str(output)],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            player = (output / 'src/modules/utils/player/Player.cpp').read_text()
            self.assertIn('v2_sd_fopen', player)
            self.assertNotIn('sim_v2_join_aborted_player', player)
            self.assertNotIn('sim_v2_player_fopen', player)
            self.assertIn('SimV2CommandScope', (output / 'src/Dispatcher.cpp').read_text())
            manifest = json.loads((output / 'host-stage-manifest.json').read_text())
            self.assertIn('src/modules/utils/player/Player.cpp', manifest['instrumentation_merged_files'])
            self.assertEqual(manifest['superseded_simulator_adaptations']['src/modules/utils/player/Player.cpp'],
                             ['cooperative-player-join', 'simulator-player-file-adapter'])

    def test_rejects_conflicting_instrumentation_without_publishing(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            patcher = root / 'patcher.py'
            patcher.write_text("""import pathlib, sys
p = pathlib.Path(sys.argv[1]) / 'modules/utils/player/Player.cpp'
s = p.read_text()
p.write_text(s.replace('this->current_file_handler = fopen( this->filename.c_str(), "r");', 'this->current_file_handler = nullptr;'))
""")
            output = root / 'output'
            result = subprocess.run([sys.executable, str(TOOL), '--firmware', str(FIRMWARE),
                                     '--source-stager', str(SOURCE_STAGER),
                                     '--instrumentation-stager', str(patcher), '--output', str(output)],
                                    capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(output.exists())

    def test_refuses_checkout_and_existing_destinations(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            shutil.copytree(FIRMWARE, source)
            nested = source / 'out'
            self.assertNotEqual(self.command(source, nested).returncode, 0)
            self.assertFalse(nested.exists())
            occupied = root / 'occupied'
            occupied.mkdir()
            (occupied / 'keep').write_text('unchanged')
            self.assertNotEqual(self.command(source, occupied).returncode, 0)
            self.assertEqual((occupied / 'keep').read_text(), 'unchanged')

    def test_rejects_incompatible_firmware_without_publishing(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            shutil.copytree(FIRMWARE, source)
            (source / 'src/CommandShell.cpp').write_text('unsupported source')
            output = root / 'out'
            self.assertNotEqual(self.command(source, output).returncode, 0)
            self.assertFalse(output.exists())

    def test_rejects_source_symlinks_instead_of_silently_copying_or_omitting_them(self):
        for directory in (False, True):
            with self.subTest(directory=directory), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                source = root / 'source'
                shutil.copytree(FIRMWARE, source)
                outside = root / 'outside'
                if directory:
                    outside.mkdir()
                    (outside / 'external.cpp').write_text('external source')
                else:
                    outside.write_text('external source')
                (source / 'src/external-link').symlink_to(outside, target_is_directory=directory)
                output = root / 'out'
                self.assertNotEqual(self.command(source, output).returncode, 0)
                self.assertFalse(output.exists())

    def test_rejects_special_source_files_before_copying(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / 'source'
            shutil.copytree(FIRMWARE, source)
            os.mkfifo(source / 'src/special')
            output = root / 'out'
            self.assertNotEqual(self.command(source, output).returncode, 0)
            self.assertFalse(output.exists())

    def test_rejects_incomplete_or_changing_source_snapshot(self):
        for mutation in ('staged', 'source', 'omitted'):
            with self.subTest(mutation=mutation), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                source = root / 'source'
                shutil.copytree(FIRMWARE, source)
                stager = root / 'modified_stager.py'
                target = 'sys.argv[1]' if mutation == 'source' else 'sys.argv[2]'
                change = 'p.unlink()\n' if mutation == 'omitted' else 'p.write_bytes(p.read_bytes() + b"\\n// changed during staging\\n")\n'
                stager.write_text(
                    'import pathlib, subprocess, sys\n'
                    f'subprocess.run([sys.executable, {str(SOURCE_STAGER)!r}, '
                    'sys.argv[1], sys.argv[2]], check=True)\n'
                    f'p = pathlib.Path({target}) / "src/robot/Robot.cpp"\n'
                    + change)
                output = root / 'out'
                self.assertNotEqual(self.command(source, output, stager).returncode, 0)
                self.assertFalse(output.exists())

    def command(self, source, output, stager=SOURCE_STAGER):
        return subprocess.run([sys.executable, str(TOOL), '--firmware', str(source),
                               '--source-stager', str(stager), '--output', str(output)],
                              capture_output=True, text=True)

    def stage(self, source, output):
        result = self.command(source, output)
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == '__main__':
    unittest.main()
