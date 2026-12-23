"""Crash boundaries for isolated Linux machine-directory migration."""
import fcntl
import json
import os
import subprocess
from pathlib import Path
import sys
import tempfile
import unittest

from discovery import ROOT, files
sys.path.insert(0, str(ROOT / 'tools/machine_packages'))
from migrate import execute


class Interrupted(Exception):
    pass


class Migration(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.cli = Path(os.environ['SMOOTHIE_BENCH_CLI'])
        self.key = 'makera_z1'
        self.machines = self.root / 'machines'
        self.machines.mkdir()
        self.original = self.machines / (self.key + '.toml')
        self.original.write_bytes((ROOT / 'crates/bench_config/templates' / self.key / 'machine.toml').read_bytes())
        self.card = self.root / 'fleet/board0/sd/job.nc'
        self.card.parent.mkdir(parents=True)
        self.card.write_bytes(b'old')
        (self.card.parents[1] / 'board.toml').write_text('board_id="board0"\nmachine_id="makera_z1"\n[sd]\nkind="folder"')
        self.lock = self.root / 'fleet/.lock'
        self.lock.touch()

    def migrate(self, action='apply', fail=None):
        def checkpoint(phase):
            if fail == phase:
                raise Interrupted()
        return execute(self.root, self.cli, action, checkpoint)

    def test_preview_lock_and_rollback(self):
        before = files(self.root)
        self.assertEqual(self.migrate('preview')['machines'][0]['boards'], ['board0'])
        self.assertEqual(files(self.root), before)
        with self.lock.open() as handle:
            fcntl.flock(handle, fcntl.LOCK_EX)
            with self.assertRaises(BlockingIOError):
                self.migrate()
        self.assertEqual(files(self.root), before)
        for state in ['planned', 'staged', 'validated', 'published', 'verified']:
            with self.subTest(state=state):
                with self.assertRaises(Interrupted):
                    self.migrate(fail=state)
                self.assertEqual(self.migrate()['phase'], 'verified')
                self.assertEqual(self.migrate()['phase'], 'verified')
                self.card.write_bytes(b'new')
                with self.assertRaises(Interrupted):
                    self.migrate('rollback', 'reverting')
                self.assertEqual(self.migrate('rollback')['phase'], 'rolled_back')
                self.assertEqual(self.migrate('rollback')['phase'], 'rolled_back')
                self.assertEqual(self.card.read_bytes(), b'new')
                self.assertEqual(files(self.machines), {self.original.name: before['machines/' + self.original.name]})

    def test_changed_after_publication(self):
        self.migrate()
        (self.machines / self.key / 'geometry.toml').write_text('user edit')
        with self.assertRaisesRegex(ValueError, 'changed'):
            self.migrate('rollback')

    def test_invalid_metadata_and_duplicate(self):
        meta = self.original.with_suffix('.meta.json')
        meta.write_text('broken')
        with self.assertRaises(ValueError):
            self.migrate()
        meta.write_text(json.dumps({'revision': 1, 'hash': 'a' * 64}))
        (self.machines / self.key).mkdir()
        with self.assertRaises(ValueError):
            self.migrate()

    def test_source_change_after_validation(self):
        with self.assertRaises(Interrupted):
            self.migrate(fail='validated')
        with self.original.open('a') as f:
            f.write('\n# external edit\n')
        with self.assertRaisesRegex(ValueError, 'changed'):
            self.migrate()

    def test_interruption_after_exchange(self):
        from unittest.mock import patch
        from migrate import exchange
        def crash(a, b):
            exchange(a, b)
            raise Interrupted()
        for action, expected in [('apply', 'verified'), ('rollback', 'rolled_back')]:
            with patch('migrate.exchange', crash), self.assertRaises(Interrupted):
                self.migrate(action)
            self.assertEqual(self.migrate(action)['phase'], expected)

    def test_no_space_and_denied_write(self):
        from unittest.mock import patch
        from types import SimpleNamespace
        before = files(self.machines)
        with patch('migrate.shutil.disk_usage', return_value=SimpleNamespace(free=0)):
            with self.assertRaises(OSError):
                self.migrate()
        with patch('migrate.stage', side_effect=PermissionError()):
            with self.assertRaises(PermissionError):
                self.migrate()
        self.assertEqual(files(self.machines), before)
        self.assertEqual(self.migrate()['phase'], 'verified')

    def test_changed_image_and_stale_mirror(self):
        board = self.card.parents[1]
        spec = board / 'board.toml'
        spec.write_text(spec.read_text().replace('folder', 'image'))
        image = board / 'sd.img'
        def pack(folder, dest):
            subprocess.run([self.cli, 'sd', 'create', '--size-mib', '64', '--from', folder,
                            '--image', dest], stdout=subprocess.DEVNULL, check=True)
        pack(self.card.parent, image)
        self.migrate()
        update = self.root / 'updated'
        nested = update / 'programs' / 'a long filename for a binary file.bin'
        nested.parent.mkdir(parents=True)
        nested.write_bytes(bytes(range(256)))
        pack(update, self.root / 'updated.img')
        (self.root / 'updated.img').replace(image)
        self.migrate('rollback')
        extracted = self.root / 'restored'
        subprocess.run([self.cli, 'sd', 'extract', '--image', image, '--to', extracted],
                       stdout=subprocess.DEVNULL, check=True)
        self.assertEqual(files(extracted), files(update))
        self.assertEqual(self.card.read_bytes(), b'old')
