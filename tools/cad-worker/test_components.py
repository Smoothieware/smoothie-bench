"""Designer catalogue pins, offline reuse and conflicting mounts."""
import tempfile
from pathlib import Path
import unittest

from components import catalogue, expand, vendor
from recipe import build


class Components(unittest.TestCase):
    def setUp(self):
        self.items = catalogue()
        self.rail = dict(id='left', component='linear_rail_mgn', link='frame',
                         digest=self.items['linear_rail_mgn']['digest'],
                         values={'rail_length_mm': 400}, translation=[20,0,0])

    def test_pins_and_disconnected_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            recipe = {'schema_version':1, 'components':[self.rail, dict(self.rail, id='right', translation=[-20,0,0])]}
            vendor(recipe, root)
            self.assertEqual(len(list(root.glob('*.toml'))), 1)
            doc = expand(recipe, root)
            objects = build(doc)
            self.assertEqual(len(objects), 4)
            self.assertEqual(objects[0]['translation'], [20,0,0])
            self.assertEqual(objects[2]['translation'], [-20,0,0])
            self.assertIs(objects[0]['solid'], objects[2]['solid'])
            next(root.glob('*.toml')).write_text('changed')
            with self.assertRaisesRegex(ValueError, 'digest'):
                expand(recipe, root)

    def test_missing_bad_parameters_and_unverified_rights(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError):
                expand({'schema_version':1, 'components':[self.rail]}, root)
            for args in [dict(values={'rail_length_mm': -10}), dict(digest='0'*64),
                         dict(hole_pitch_mm=35), dict(component='unknown')]:
                with self.subTest(args=args), self.assertRaises(ValueError):
                    expand({'schema_version':1,'components':[dict(self.rail, **args)]})
            with self.assertRaises(ValueError):
                vendor({'components':[dict(self.rail, component='unknown')]}, root)

    def test_every_pinned_default_constructs(self):
        self.assertEqual(len(self.items), 357)
        for key, entry in self.items.items():
            ref = dict(id='component', component=key, link='frame', digest=entry['digest'])
            with self.subTest(key=key):
                self.assertTrue(build(expand({'schema_version':1, 'components':[ref]})))
