"""Synthetic evidence must cover the exact population and pinned inputs."""
import unittest
from baseline import verify


class CoverageTests(unittest.TestCase):
    def setUp(self):
        self.inventory = {'templates': [{'id': 'mill', 'source': 'a'}],
                          'installed': {'machines': [{'id': 'mill', 'source': 'b'}]}}
        self.rows = [dict(group=g, machine='mill', source=s, expected='pose', actual='pose',
                          binary='release', scenario='initial', consumer='cli', mode='offline')
                     for g, s in [('templates', 'a'), ('installed', 'b')]]

    def test_separate_instances(self):
        self.assertEqual(verify(self.inventory, self.rows, 'release'), 2)

    def test_missing_duplicate_and_stale(self):
        for rows in [self.rows[:1], self.rows * 2, *[
                [self.rows[0], dict(self.rows[1], **{field: 'different'})]
                for field in ('source', 'actual', 'binary', 'scenario', 'consumer', 'mode')]]:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                verify(self.inventory, rows, 'release')


class InputRevisionTests(unittest.TestCase):
    def test_consumers_refuse_stale_or_replaced_packages(self):
        from baseline import check_template_inputs
        from discovery import digest
        from pathlib import Path
        import tempfile
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            package = folder / 'templates-mill'
            package.mkdir()
            manifest = package / 'manifest.toml'
            manifest.write_bytes(b'original')
            row = dict(group='templates', machine='mill', source='revision',
                       package=digest(manifest), verdict='pass')
            check_template_inputs(folder, {'mill': 'revision'}, [row])
            with self.assertRaises(ValueError):
                check_template_inputs(folder, {'mill': 'new revision'}, [row])
            manifest.write_bytes(b'changed')
            with self.assertRaises(ValueError):
                check_template_inputs(folder, {'mill': 'revision'}, [row])
