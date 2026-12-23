"""Resolve content-addressed uploaded meshes and their redistribution records."""
import json
import re
import struct
import tomllib

from migrate import checksum, DOCUMENTS


def references(value):
    if isinstance(value, dict):
        if 'mesh_file' in value:
            yield value['mesh_file']['path']
        for child in value.values():
            yield from references(child)
    elif isinstance(value, list):
        for child in value:
            yield from references(child)


def inspect_glb(path):
    with path.open('rb') as stream:
        header = stream.read(20)
        if len(header) != 20:
            raise ValueError('missing GLB header')
        magic, version, length, size, kind = struct.unpack('<4sIII4s', header)
        if (magic != b'glTF' or version != 2 or length != path.stat().st_size
                or kind != b'JSON' or size % 4 or size > length - 20):
            raise ValueError('invalid GLB header')
        scene = json.loads(stream.read(size))
        if (not isinstance(scene, dict) or scene.get('asset', {}).get('version') != '2.0'
                or not scene.get('meshes')):
            raise ValueError('expected GLB 2 mesh')
        for field in ('buffers', 'images'):
            if any('uri' in asset for asset in scene.get(field, [])):
                raise ValueError('mesh requires non-embedded resource')
        chunk = stream.read(8)
        if len(chunk) != 8:
            raise ValueError('missing GLB binary chunk')
        count, kind = struct.unpack('<I4s', chunk)
        if kind != b'BIN\0' or count % 4 or size + count + 28 != length:
            raise ValueError('invalid GLB binary chunk')


def mesh_assets(package, root, machine):
    paths = set()
    for name in DOCUMENTS[:-1]:
        with (package / name).open('rb') as stream:
            paths.update(references(tomllib.load(stream)))
    assets = {}
    for relative in sorted(paths):
        if not re.fullmatch(re.escape(machine) + r'/[0-9a-f]{32}\.glb', relative):
            raise ValueError(f'unsupported mesh reference: {relative}')
        mesh = root / 'meshes' / relative
        if mesh.parent.is_symlink() or mesh.parent.parent.is_symlink():
            raise ValueError('linked mesh folder')
        fingerprint = checksum(mesh)
        if mesh.stem != fingerprint[:32] or mesh.stat().st_size > 64 << 20:
            raise ValueError(f'mesh digest or size mismatch: {relative}')
        inspect_glb(mesh)
        rights = mesh.with_suffix('.rights.toml')
        if rights.is_symlink() or not rights.is_file() or rights.stat().st_size > 1024**2:
            raise ValueError(f'missing or invalid mesh rights: {relative}')
        with rights.open('rb') as stream:
            record = tomllib.load(stream)
        if (record.get('sha256') != fingerprint or record.get('redistribute') is not True
                or any(not isinstance(record.get(k), str) or not record[k].strip()
                       for k in ('licence', 'author', 'source', 'notice'))):
            raise ValueError(f'mesh rights do not permit redistribution: {relative}')
        for path in (mesh, rights):
            assets[path.relative_to(root).as_posix()] = path
    return assets
