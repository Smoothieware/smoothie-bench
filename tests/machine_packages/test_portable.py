"""Offline ZIP exchange with synthetic boards and actual FAT32."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zipfile

from discovery import ROOT, files
sys.path.insert(0, str(ROOT / 'tools/machine_packages'))
from portable import export, restore


class Portable(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.cli = Path(os.environ['SMOOTHIE_BENCH_CLI'])
        self.key = 'makera_z1'
        self.src = self.root / 'src'
        self.board = self.src / 'fleet/board0'
        self.card = self.board / 'sd'
        self.card.mkdir(parents=True)
        (self.src / 'fleet/.lock').touch()
        (self.card / 'config.ini').write_bytes(b'[test]\n')
        (self.card / 'simulation.ini').touch()
        (self.card / 'jobs').mkdir()
        (self.card / 'www').mkdir()
        (self.card / 'jobs/a long test file.bin').write_bytes(bytes(range(256)))
        self.spec = self.board / 'board.toml'
        self.spec.write_text(f'board_id="board0"\nmachine_id="{self.key}"\nname="Test"\nautostart=true\n'
                             '[ports]\nbind="0.0.0.0"\nredirects=[]\n[sd]\nkind="folder"\n')
        machines = self.src / 'machines'
        machines.mkdir()
        model = ROOT / 'crates/bench_config/templates' / self.key / 'machine.toml'
        (machines / (self.key + '.toml')).write_bytes(model.read_bytes())
        self.archive = self.root / 'out.zip'
        self.destination = self.root / 'clean'

    def test_modes(self):
        for mode in ('design', 'config', 'full'):
            with self.subTest(mode=mode):
                output = self.root / (mode + '.zip')
                dest = self.root / mode
                export(self.src, self.cli, self.key, mode, output)
                restore(output, self.cli, dest)
                again = self.root / (mode + '-again.zip')
                export(dest, self.cli, self.key, mode, again)
                with zipfile.ZipFile(output) as first, zipfile.ZipFile(again) as second:
                    self.assertEqual(first.namelist(), second.namelist())
                    for name in first.namelist():
                        self.assertEqual(first.read(name), second.read(name))
                board = dest / 'fleet/board0'
                if mode == 'design':
                    self.assertFalse(board.exists())
                    continue
                spec = tomllib.loads((board / 'board.toml').read_text())
                self.assertFalse(spec['autostart'])
                self.assertEqual(spec['ports']['bind'], '127.0.0.1')
                actual = files(board / 'sd')
                self.assertEqual((board / 'sd/www').is_dir(), mode == 'full')
                expected = files(self.card)
                if mode == 'config':
                    del expected['jobs/a long test file.bin']
                self.assertEqual(actual, expected)

    def test_image(self):
        self.spec.write_text(self.spec.read_text().replace('kind="folder"', 'kind="image"\nsize_mib=64'))
        image = self.board / 'sd.img'
        subprocess.run([self.cli, 'sd', 'create', '--size-mib', '64', '--from', self.card,
                        '--image', image], check=True, stdout=subprocess.DEVNULL)
        (self.card / 'config.ini').write_bytes(b'stale')
        state = self.board / 'sd.image-state'
        state.write_text('open\n')
        with self.assertRaisesRegex(ValueError, 'synchron'):
            export(self.src, self.cli, self.key, 'full', self.archive)
        state.write_text('synced\n')
        export(self.src, self.cli, self.key, 'full', self.archive)
        restore(self.archive, self.cli, self.destination)
        board = self.destination / 'fleet/board0'
        self.assertEqual(files(board)['sd.img'], files(self.board)['sd.img'])
        self.assertEqual((board / 'sd/config.ini').read_bytes(), b'[test]\n')

    def test_unlisted_content(self):
        export(self.src, self.cli, self.key, 'config', self.archive)
        with zipfile.ZipFile(self.archive, 'a') as archive:
            archive.writestr('../outside', 'forbidden')
        with self.assertRaises(ValueError):
            restore(self.archive, self.cli, self.destination)
        self.assertFalse(self.destination.exists())

    def test_mesh_rights_and_closure(self):
        import hashlib
        import json
        import re
        import struct
        # Synthetic, self-contained triangle.
        vertices = struct.pack('<9f', 0, 0, 0, 1, 0, 0, 0, 1, 0)
        scene = dict(asset=dict(version='2.0'), nodes=[dict(mesh=0)], scenes=[dict(nodes=[0])],
                     meshes=[dict(primitives=[dict(attributes=dict(POSITION=0))])],
                     buffers=[dict(byteLength=36)], bufferViews=[dict(buffer=0, byteLength=36)],
                     accessors=[dict(bufferView=0, componentType=5126, count=3, type='VEC3',
                                     min=[0, 0, 0], max=[1, 1, 0])])
        data = json.dumps(scene).encode()
        data += b' ' * (-len(data) % 4)
        blob = (struct.pack('<4sIII4s', b'glTF', 2, 28+len(data)+36, len(data), b'JSON') + data
                + struct.pack('<I4s', 36, b'BIN\0') + vertices)
        sha = hashlib.sha256(blob).hexdigest()
        relative = f'{self.key}/{sha[:32]}.glb'
        source = self.src / 'machines' / (self.key + '.toml')
        source.write_text(re.sub(r'box = \{ size = \[[^]]+\] \}', 'mesh_file = { path = "' + relative + '" }',
                                 source.read_text(), count=1))
        mesh = self.src / 'meshes' / relative
        mesh.parent.mkdir(parents=True)
        mesh.write_bytes(blob)
        rights = mesh.with_suffix('.rights.toml')
        for allowed in (None, 'false', 'true'):
            if allowed:
                rights.write_text(f'sha256="{sha}"\nredistribute={allowed}\nlicence="CC0-1.0"\n'
                                  'author="test"\nsource="synthetic test"\nnotice="test fixture"\n')
            if allowed != 'true':
                with self.assertRaisesRegex(ValueError, 'rights'):
                    export(self.src, self.cli, self.key, 'design', self.archive)
                self.assertFalse(self.archive.exists())
        export(self.src, self.cli, self.key, 'design', self.archive)
        restore(self.archive, self.cli, self.destination)
        self.assertEqual(files(self.src / 'meshes'), files(self.destination / 'meshes'))
        mesh.write_bytes(b'changed')
        with self.assertRaisesRegex(ValueError, 'digest'):
            export(self.src, self.cli, self.key, 'design', self.root / 'bad.zip')
