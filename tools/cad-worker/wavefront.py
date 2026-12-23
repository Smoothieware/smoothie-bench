"""Resolve OBJ materials exclusively from explicitly supplied local assets."""
from pathlib import PurePosixPath


def directives(data):
    for line in data.decode('utf-8-sig').splitlines():
        fields = line.partition('#')[0].strip().split(None, 1)
        if len(fields) == 2:
            yield fields[0].lower(), fields[1]


def local_name(name):
    path = PurePosixPath(name)
    if (path.is_absolute() or str(path) != name or '..' in path.parts or ':' in name
            or '\\' in name or any(part.startswith('.') for part in path.parts)):
        raise ValueError(f'unsafe OBJ asset: {name}')
    return name


def resolve_obj(raw, supplied):
    """Merge library text for readers that accept only one mtllib directive."""
    from PIL import Image
    import io

    needed = set()
    materials = set()
    used = set()
    libraries = []
    resolver = {}
    for key, name in directives(raw):
        if key == 'usemtl':
            used.add(name)
        if key != 'mtllib':
            continue
        local_name(name)
        if name not in supplied or not name.lower().endswith('.mtl'):
            raise ValueError(f'missing OBJ material library: {name}')
        needed.add(name)
        text = supplied[name]
        libraries.append(text)
        for field, value in directives(text):
            if field == 'newmtl':
                if value in materials:
                    raise ValueError(f'duplicate OBJ material: {value}')
                materials.add(value)
            elif field == 'map_kd':
                local_name(value)
                relative = str(PurePosixPath(name).parent / value)
                if relative not in supplied:
                    raise ValueError(f'missing OBJ texture: {relative}')
                if value in resolver and resolver[value] != supplied[relative]:
                    raise ValueError(f'ambiguous OBJ texture: {value}')
                with Image.open(io.BytesIO(supplied[relative]), formats=['PNG', 'JPEG']) as image:
                    if image.width * image.height > 16777216:
                        raise ValueError('oversized OBJ texture')
                    image.load()
                needed.add(relative)
                resolver[value] = supplied[relative]
            elif field.startswith('map_') or field in ('bump', 'disp', 'decal', 'refl'):
                raise ValueError(f'unsupported OBJ texture channel: {field}')
    if used - materials or needed != set(supplied):
        raise ValueError('missing material or unrelated OBJ asset')
    if libraries:
        resolver['merged.mtl'] = b'\n'.join(libraries)
        lines = [line for line in raw.decode('utf-8-sig').splitlines()
                 if line.strip().lower().split()[:1] != ['mtllib']]
        raw = ('mtllib merged.mtl\n' + '\n'.join(lines) + '\n').encode()
    return raw, resolver
