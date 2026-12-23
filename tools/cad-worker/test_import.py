"""One asymmetric synthetic part through each mesh importer."""
import tempfile
import unittest
from pathlib import Path
import trimesh
from worker import import_mesh


class MeshTests(unittest.TestCase):
    def test_scale_and_axes(self):
        for fmt, unit in [('obj','mm'), ('stl','mm'), ('3mf',None), ('glb',None)]:
            with self.subTest(fmt=fmt), tempfile.TemporaryDirectory() as folder:
                root = Path(folder)
                path = root / ('part.' + fmt)
                model = trimesh.creation.box(extents=[.002,.006,.004] if fmt=='glb' else [2,4,6])
                model.export(path)
                before = path.read_bytes()
                report = import_mesh(path, root / 'converted', unit)
                self.assertEqual(report['triangles'], 12)
                for actual, expected in zip(report['size_mm'], [2,4,6], strict=True):
                    self.assertAlmostEqual(actual, expected, places=5)
                self.assertEqual((root / 'converted/models' / path.name).read_bytes(), before)
                self.assertTrue((root / 'converted/cache/assembly.glb').is_file())

    def test_unknown_stl_units(self):
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder) / 'part.stl'
            source.write_bytes(trimesh.creation.box().export(file_type='stl'))
            with self.assertRaises(ValueError):
                import_mesh(source, Path(folder) / 'dest', None)

    def test_obj_asset_closure(self):
        import json
        import struct
        from PIL import Image
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            obj = root / 'mount.obj'
            obj.write_text('mtllib surface.mtl\no mount\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\n'
                           'vt 0 0\nvt 1 0\nvt 0 1\nvt 1 1\nusemtl paint\ng left\nf 1/1 2/2 3/3\n'
                           'g right\nf 2/2 4/4 3/3\n')
            mtl = root / 'surface.mtl'
            mtl.write_text('newmtl paint\nKd 1 1 1\nmap_Kd paint.png\n')
            texture = root / 'paint.png'
            Image.new('RGB', (2, 2), 'green').save(texture)
            with self.assertRaisesRegex(ValueError, 'missing'):
                import_mesh(obj, root / 'missing', 'mm')
            report = import_mesh(obj, root / 'dest', 'mm', [mtl, texture])
            self.assertEqual(len(report['nodes']), 2)
            for original in (obj, mtl, texture):
                self.assertEqual(original.read_bytes(), (root / 'dest/models' / original.name).read_bytes())
            data = (root / 'dest/cache/assembly.glb').read_bytes()
            scene = json.loads(data[20:20+struct.unpack_from('<I', data, 12)[0]])
            self.assertTrue(scene['images'])
            self.assertIn('TEXCOORD_0', scene['meshes'][0]['primitives'][0]['attributes'])
            obj.write_text('mtllib ../surface.mtl\n')
            with self.assertRaisesRegex(ValueError, 'unsafe'):
                import_mesh(obj, root / 'external', 'mm', [mtl])
