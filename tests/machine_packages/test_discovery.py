"""Identity mismatches must fail even when totals agree."""
import unittest
from discovery import reconcile


class DiscoveryTests(unittest.TestCase):
    def test_equal_counts_hide_replacement(self):
        with self.assertRaisesRegex(ValueError, 'lathe'):
            reconcile(['mill', 'lathe'], ['mill', 'laser'])

    def test_duplicate_registry(self):
        with self.assertRaisesRegex(ValueError, 'duplicate'):
            reconcile(['mill', 'mill'], ['mill'])

    def test_order_does_not_change_membership(self):
        reconcile(['laser', 'mill'], ['mill', 'laser'])


class SplitDiscoveryTests(unittest.TestCase):
    def setUp(self):
        import tempfile
        from pathlib import Path
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        self.source = self.directory / 'machine.toml'
        self.source.write_text('schema_version=3\nmachine_id="mill"\n[[tree.links]]\nlink_id="base"\n')
        for layer in ('geometry', 'collision'):
            (self.directory / (layer + '.toml')).write_text('schema_version=1\n[links]\nbase=[{tag="fixture"}]\n')
        self.seal()

    def seal(self):
        from discovery import digest
        hashes = [f'"{name}.toml"="{digest(self.directory / (name + ".toml"))}"'
                  for name in ('machine', 'geometry', 'collision')]
        (self.directory / 'manifest.toml').write_text(
            'package_version=1\nmachine_id="mill"\n[files]\n' + '\n'.join(hashes))

    def test_split_counts_and_source_revision(self):
        from discovery import definition
        before = definition(self.source, 'mill')
        self.assertEqual(before['links'][0]['visuals'], 1)
        self.assertEqual(before['links'][0]['collisions'], 1)
        (self.directory / 'geometry.toml').write_text('schema_version=1\n[links]\nbase=[]\n')
        with self.assertRaisesRegex(ValueError, 'geometry'):
            definition(self.source, 'mill')
        self.seal()
        after = definition(self.source, 'mill')
        self.assertNotEqual(before['source'], after['source'])
        self.assertEqual(after['links'][0]['visuals'], 0)

    def test_wrong_owner(self):
        from discovery import definition
        (self.directory / 'collision.toml').write_text('schema_version=1\n[links]\nother=[]\n')
        self.seal()
        with self.assertRaisesRegex(ValueError, 'other'):
            definition(self.source, 'mill')
