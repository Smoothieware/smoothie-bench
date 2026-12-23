"""Verify every STEP occurrence survived tessellation under its mechanical link."""
from hashlib import sha256
import json
import struct
import tomllib
from detail import LEVELS


def digest(value):
    return sha256(json.dumps(value, allow_nan=False, sort_keys=True).encode()).hexdigest()


def inspect_scene(path):
    with path.open('rb') as stream:
        magic, version, size, length, kind = struct.unpack('<4sIIII', stream.read(20))
        if (magic, version, size, kind) != (b'glTF', 2, path.stat().st_size, 0x4e4f534a):
            raise ValueError('invalid GLB header')
        scene = json.loads(stream.read(length))
    nodes = scene['nodes']
    owners = {}
    for parent in nodes:
        for index in parent.get('children', []):
            node = nodes[index]
            if 'mesh' not in node:
                continue
            name = node['name']
            if name in owners:
                raise ValueError(f'duplicate occurrence {name}')
            owners[name] = parent['name']
    if sum('mesh' in node for node in nodes) != len(owners):
        raise ValueError('unbound mesh')
    return owners, dict(instances=len(owners), meshes=len(scene['meshes']), bytes=size)


def write_map(root, links, source, step):
    owners, stats = inspect_scene(root / 'cache/assembly.glb')
    for name in list(LEVELS)[1:]:
        if inspect_scene(root / 'cache' / name)[0] != owners:
            raise ValueError(f'changed rigid group assignments in {name}')
    lines = ['schema_version = 1', 'owner = "generated"', 'units = "mm"',
             f'source_sha256 = "{source}"', f'step_sha256 = "{step}"']
    for link, entries in links.items():
        for index, entry in enumerate(entries):
            name = entry.get('id', f'{link}_{index}')
            if owners.pop(name, None) != link:
                raise ValueError(f'unresolved occurrence {name} on link {link}')
            part = digest(entry.get('shape', entry.get('part')))
            color = digest([entry.get('material_name'), entry.get('color', [0.5, 0.5, 0.5, 1])])
            lines.extend(['', '[[occurrences]]', f'id = {json.dumps(name, ensure_ascii=False)}',
                          f'link = {json.dumps(link, ensure_ascii=False)}', f'ordinal = {index}',
                          f'part = "{part}"', f'material = "{color}"'])
    if owners:
        raise ValueError('unmapped assembly nodes')
    text = '\n'.join(lines) + '\n'
    if len(tomllib.loads(text)['occurrences']) != stats['instances']:
        raise ValueError('incomplete assembly map')
    (root / 'assembly.map.toml').write_text(text)
