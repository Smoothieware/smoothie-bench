"""Decode mesh-only sources inside the conversion namespace."""
import io
import json
import math
from pathlib import PurePosixPath
import struct
import zipfile

import trimesh

MM = {'mm': 1, 'millimeter': 1, 'millimeters': 1, 'micron': .001, 'cm': 10, 'centimeter': 10,
      'in': 25.4, 'inch': 25.4, 'foot': 304.8, 'm': 1000, 'meter': 1000}


def check_archive(raw):
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        seen = set()
        budget = 128 << 20
        for item in archive.infolist():
            name = PurePosixPath(item.filename)
            key = str(name).casefold()
            budget -= item.file_size
            if (name.is_absolute() or '..' in name.parts or chr(92) in item.filename or key in seen
                    or len(seen) >= 512 or budget < 0 or item.file_size > 500 * max(1, item.compress_size)):
                raise ValueError('invalid 3MF archive')
            seen.add(key)


def convert(request, source, output):
    kind = request['kind']
    raw = (source / request['name']).read_bytes()
    resolver = {}
    options = {}
    if kind == 'obj':
        from wavefront import resolve_obj
        supplied = {name: (source / name).read_bytes() for name in request['assets']}
        raw, resolver = resolve_obj(raw, supplied)
        options = dict(split_objects=True, split_groups=True, group_material=True)
    if kind == '3mf':
        check_archive(raw)
    if kind == 'glb':
        magic, version, length, size, tag = struct.unpack_from('<4sIIII', raw)
        if (magic, version, length, tag) != (b'glTF', 2, len(raw), 0x4e4f534a):
            raise ValueError('invalid GLB header')
        doc = json.loads(raw[20:20+size])
        if doc.get('animations') or doc.get('skins') or doc.get('extensionsRequired'):
            raise ValueError('animation, skin or required extension needs review')
        if any('uri' in entry for key in ('images','buffers') for entry in doc.get(key, [])):
            raise ValueError('expected embedded GLB data')
    scene = trimesh.load_scene(io.BytesIO(raw), file_type=kind, resolver=resolver,
                               allow_remote=False, process=False, **options)
    if not scene.geometry or not scene.graph.nodes_geometry:
        raise ValueError('no surfaces')
    count = sum(len(scene.geometry[scene.graph[node][1]].faces) for node in scene.graph.nodes_geometry)
    if not 0 < count <= 1000000:
        raise ValueError('outside triangle budget')
    unit = 'm' if kind == 'glb' else request['unit']
    if kind == '3mf':
        unit = scene.metadata.get('units', 'millimeters')
    if unit not in MM:
        raise ValueError(f'unknown units: {unit}')
    extent = scene.extents.tolist()
    if not all(map(math.isfinite, extent)):
        raise ValueError('invalid bounds')
    if kind == 'glb':
        extent = [extent[0], extent[2], extent[1]]
        display = raw
    else:
        scene.apply_scale(MM[unit] / 1000)
        scene.apply_transform(trimesh.transformations.rotation_matrix(-math.pi/2, [1,0,0]))
        display = scene.export(file_type='glb')
    if len(display) > 50 << 20:
        raise ValueError('display exceeds mesh budget')
    (output / 'assembly.glb').write_bytes(display)
    report = dict(size_mm=[x * MM[unit] for x in extent], triangles=count, unit=unit,
                  nodes=list(scene.graph.nodes_geometry))
    (output / 'inspection.json').write_text(json.dumps(report, allow_nan=False))
