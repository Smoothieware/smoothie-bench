"""Resolve pinned, project-authored catalogue schematics into ordinary recipe operations."""
from functools import lru_cache
import hashlib
import json
import math
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[2] / 'crates'
INDEX = ROOT / 'bench_config/components/catalogue-1.toml'


@lru_cache(maxsize=1)
def catalogue():
    index = tomllib.loads(INDEX.read_text())
    if (index['schema_version'], index['revision'], index['licence'], index['geometry']) != (
            1, 1, 'GPL-3.0-or-later', 'schematic'):
        raise ValueError('unsupported component catalogue or rights')
    pins = {}
    for path, digest in index['digests'].items():
        if not re.fullmatch(r'[a-z0-9_]+/[a-z0-9_]+\.toml', path):
            raise ValueError('invalid component location')
        key = Path(path).stem
        if key in pins:
            raise ValueError('ambiguous component')
        pins[key] = dict(digest=digest, path=ROOT / 'bench_design/catalogue' / path)
    return pins


def source(ref, folder=None):
    key = ref['component']
    pin = catalogue().get(key)
    if not pin or pin['digest'] != ref['digest']:
        raise ValueError(f'{key}: unknown revision or unverified rights')
    path = pin['path'] if folder is None else folder / (pin['digest'] + '.toml')
    if path.is_symlink() or not path.is_file() or path.stat().st_size > 1024**2:
        raise ValueError(f'{key}: missing component')
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != pin['digest']:
        raise ValueError(f'{key}: component digest mismatch')
    return data


def vendor(doc, folder, origin=None):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError('expected a component directory')
    for ref in doc['components']:
        data = source(ref, origin)
        dest = folder / (ref['digest'] + '.toml')
        if not dest.exists():
            with dest.open('xb') as stream:
                stream.write(data)
        source(ref, folder)


def parameters(entry, settings):
    params = {p['key']: p for p in entry.get('params', [])}
    if set(settings) - params.keys():
        raise ValueError('unknown component parameter')
    result = {}
    for key, spec in params.items():
        default = spec['default']
        value = settings.get(key, default)
        if type(default) in (float, int):
            if (type(value) not in (float, int) or not math.isfinite(value)
                    or not spec['min'] <= value <= spec['max']
                    or (spec.get('integral') and int(value) != value)):
                raise ValueError(f'{key}: invalid quantity')
        elif type(default) != type(value):
            raise ValueError(f'{key}: invalid type')
        if 'choices' in spec and value not in spec['choices']:
            raise ValueError(f'{key}: invalid selection')
        result[key] = value
    return result


def expand(doc, folder=None):
    if 'components' not in doc:
        return doc
    parts = list(doc.get('parts', []))
    occurrences = list(doc.get('occurrences', []))
    emitted = set()
    if len(doc['components']) > 10000:
        raise ValueError('component limit')
    for ref in doc['components']:
        if set(ref) - {'id','component','link','digest','values','translation','rotation_euler_deg'}:
            raise ValueError('unsupported component attachment or field')
        entry = tomllib.loads(source(ref, folder).decode())
        values = parameters(entry, ref.get('values', {}))

        def quantity(v):
            if isinstance(v, list):
                return [quantity(n) for n in v]
            if isinstance(v, dict):
                return values[v['param']] * v['scale'] + v['offset']
            return v

        for i, primitive in enumerate(entry['visual']['primitives']):
            kind = primitive['shape']
            geometry = {k: quantity(v) for k,v in primitive.items() if k in ('size','height','radius')}
            part = dict(operation=kind, translation=quantity(primitive['center_mm']), **geometry)
            key = 'component_' + hashlib.sha256(json.dumps(part, sort_keys=True).encode()).hexdigest()
            if key not in emitted:
                parts.append(dict(id=key, **part))
                emitted.add(key)
            occurrences.append(dict(id=f"{ref['id']}_{i}", link=ref['link'], part=key,
                                    color=primitive['color'], translation=ref.get('translation',[0,0,0]),
                                    rotation_euler_deg=ref.get('rotation_euler_deg',[0,0,0])))
            if len(occurrences) > 10000:
                raise ValueError('occurrence limit')
    return dict({k:v for k,v in doc.items() if k != 'components'}, parts=parts, occurrences=occurrences)
