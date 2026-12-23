"""Use an isolated process and a synthetic single-link source."""
from pathlib import Path
import tempfile
import unittest

from worker import generate


class WorkerTests(unittest.TestCase):
    def test_isolated_export(self):
        frames = {'frame': {'translation': [0, 0, 0], 'rotation': [0, 0, 0, 1]}}
        links = {'frame': [{'shape': {'sphere': {'radius': 2}}}]}
        with tempfile.TemporaryDirectory() as directory:
            dest = Path(directory) / 'new'
            report = generate(links, frames, dest)
            self.assertEqual(report['occurrences'], 1)
            self.assertTrue((dest / 'assembly.step').is_file())
            self.assertTrue((dest / 'cache/assembly.glb').is_file())
            import tomllib
            mapping = tomllib.loads((dest / 'assembly.map.toml').read_text())
            self.assertEqual(mapping['owner'], 'generated')
            self.assertEqual(mapping['step_sha256'], report['files']['assembly.step'])
            self.assertEqual(mapping['occurrences'][0]['link'], 'frame')
            self.assertEqual(mapping['occurrences'][0]['id'], 'frame_0')
            with self.assertRaises(FileExistsError):
                generate(links, frames, dest)

    def test_missing_frame_does_not_publish(self):
        with tempfile.TemporaryDirectory() as directory:
            dest = Path(directory) / 'new'
            with self.assertRaises(ValueError):
                generate({'slide': []}, {}, dest)
            self.assertFalse(dest.exists())

    def test_cache_and_original_custody(self):
        from worker import resolve
        frames = {'frame': {}}
        links = {'frame': [{'shape': {'box': {'size': [1, 2, 3]}}}]}
        with tempfile.TemporaryDirectory() as directory:
            dest = Path(directory)
            first = resolve(links, frames, dest)
            self.assertEqual(first['action'], 'construct')
            revision = Path(first['path'])
            self.assertEqual(resolve(links, frames, dest)['action'], 'reuse')
            (revision / 'assembly.step').unlink()
            self.assertEqual(resolve(links, frames, dest)['action'], 'construct')
            self.assertEqual(resolve(links, frames, dest)['action'], 'reuse')
            (revision / 'cache/assembly.glb').write_bytes(b'broken')
            self.assertEqual(resolve(links, frames, dest)['action'], 'tessellate')
            original_step = (revision / 'assembly.step').read_bytes()
            (revision / 'cache/assembly.medium.glb').unlink()
            (revision / 'cache/assembly.coarse.glb').write_bytes(b'broken')
            self.assertEqual(resolve(links, frames, dest)['action'], 'tessellate')
            self.assertEqual(resolve(links, frames, dest)['action'], 'reuse')
            self.assertEqual(original_step, (revision / 'assembly.step').read_bytes())
            links['frame'][0]['shape']['box']['size'][0] = 4
            second = resolve(links, frames, dest)
            self.assertEqual(second['action'], 'construct')
            self.assertNotEqual(second['path'], first['path'])
            step = Path(second['path']) / 'assembly.step'
            step.write_bytes(b'edited original')
            with self.assertRaises(ValueError):
                resolve(links, frames, dest)
            self.assertEqual(step.read_bytes(), b'edited original')
            original = revision / 'assembly.step'
            source_bytes = original.read_bytes()
            imported = resolve({}, {}, dest, master=original)
            self.assertEqual(imported['action'], 'tessellate')
            self.assertEqual(original.read_bytes(), source_bytes)
            self.assertEqual(resolve({}, {}, dest, master=original)['action'], 'reuse')
            restored = Path(imported['path']) / 'assembly.step'
            restored.unlink()
            self.assertEqual(resolve({}, {}, dest, master=original)['action'], 'restore')
            self.assertEqual(restored.read_bytes(), source_bytes)

    def test_build_recipe_in_sandbox(self):
        from worker import from_recipe
        recipe = {'schema_version': 1, 'parameters': {'width': 10},
                  'parts': [{'id':'rail', 'operation':'box', 'size':['width',2,3]}],
                  'occurrences':[{'id':'bar','part':'rail','link':'fixed','count':2,
                                  'translation':['i*20',0,0]}]}
        with tempfile.TemporaryDirectory() as directory:
            dest = Path(directory) / 'recipe'
            report = from_recipe(recipe, {'fixed': {}}, dest)
            self.assertEqual(report['occurrences'], 2)
            self.assertIn(b'bar_1', (dest / 'assembly.step').read_bytes())

    def test_transparency_and_material_tags_survive_cache_repair(self):
        import json
        import struct
        from worker import resolve, DISPLAYS
        shape = dict(box=dict(size=[5, 6, 1]))
        links = {'slide': [dict(shape=shape, color=[1, 0, 0, alpha], material_name=name)
                           for alpha, name in [(0.25, 'cover'), (1, 'fork:drawbar')]]}
        with tempfile.TemporaryDirectory() as work:
            for expected in ['construct', 'tessellate']:
                result = resolve(links, {'slide': {}}, Path(work))
                self.assertEqual(result['action'], expected)
                folder = Path(result['path'])
                for name in DISPLAYS:
                    data = (folder / name).read_bytes()
                    scene = json.loads(data[20:20+struct.unpack_from('<I', data, 12)[0]])
                    for node in scene['nodes']:
                        if 'mesh' in node:
                            primitive = scene['meshes'][node['mesh']]['primitives'][0]
                            material = scene['materials'][primitive['material']]
                            source = links['slide'][int(node['name'][-1])]
                            self.assertEqual(material['name'], source['material_name'])
                            self.assertEqual(material['pbrMetallicRoughness']['baseColorFactor'], source['color'])
                            self.assertEqual(material.get('alphaMode') == 'BLEND', node['name'] == 'slide_0')
                (folder / DISPLAYS[0]).unlink()
