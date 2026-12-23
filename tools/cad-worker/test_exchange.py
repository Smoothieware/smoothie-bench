"""Round-trip a synthetic assembly through the actual STEP translator."""
import json
from pathlib import Path
import struct
import tempfile
import unittest

from exchange import publish


class ExchangeTests(unittest.TestCase):
    def test_roundtrip(self):
        shape = dict(shape=dict(box=dict(size=[10, 20, 30])), color=[1, 0, 0, 1])
        links = {'frame': [shape], 'slide': [dict(shape, offset={'translation': [25.4, 0, 0]})]}
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            publish(links, root, {'frame': {}, 'slide': {'translation': [0, 3, 5]}})
            step = (root / 'assembly.step').read_bytes()
            self.assertIn(b'ISO-10303-21', step)
            self.assertIn(b'slide', step)
            glb = (root / 'cache/assembly.glb').read_bytes()
            self.assertEqual(struct.unpack_from('<4sII', glb), (b'glTF', 2, len(glb)))
            chunk = struct.unpack_from('<I', glb, 12)[0]
            scene = json.loads(glb[20:20+chunk])
            self.assertEqual(sum('mesh' in n for n in scene['nodes']), 2)
            self.assertEqual(len(scene['meshes']), 1)
            self.assertTrue(any('slide' in n.get('name', '') for n in scene['nodes']))
            self.assertTrue(any(abs(n.get('translation', [0])[0] - 0.0254) < 1e-6 for n in scene['nodes']))
            self.assertTrue(scene['materials'])
            self.assertTrue(any(all(abs(a-b) < 1e-6 for a,b in zip(n.get('translation', [0,0,0]),
                                                                  [0, 0.005, -0.003]))
                                for n in scene['nodes']))
            with self.assertRaises(FileExistsError):
                publish(links, root)
            self.assertEqual(step, (root / 'assembly.step').read_bytes())

    def test_curved_instances_keep_frames_at_every_detail(self):
        shape = dict(shape=dict(sphere=dict(radius=20)), color=[0, 0, 1, 1])
        links = {'frame': [shape], 'slide': [dict(shape, offset={'translation': [40, 0, 0]})]}
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            publish(links, root, {'frame': {}, 'slide': {'translation': [0, 3, 5]}})
            reference = None
            previous = None
            for name in ('assembly.glb', 'assembly.medium.glb', 'assembly.coarse.glb'):
                data = (root / 'cache' / name).read_bytes()
                scene = json.loads(data[20:20+struct.unpack_from('<I', data, 12)[0]])
                identity = scene['nodes'], scene['materials']
                if reference is None:
                    reference = identity
                self.assertEqual(identity, reference)
                self.assertEqual(len(scene['meshes']), 1)
                primitive = scene['meshes'][0]['primitives'][0]
                self.assertIn('NORMAL', primitive['attributes'])
                count = scene['accessors'][primitive['indices']]['count']
                if previous is not None:
                    self.assertLess(count, previous)
                previous = count
