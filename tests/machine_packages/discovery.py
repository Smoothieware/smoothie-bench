"""Read-only structural evidence. Never start a board or modify an installation."""
import hashlib
import re
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def reconcile(registry, folders):
    for group in (registry, folders):
        repeated = sorted(key for key, n in Counter(group).items() if n > 1)
        if repeated:
            raise ValueError(f'duplicate identities: {repeated}')
    difference = sorted(set(registry) ^ set(folders))
    if difference:
        raise ValueError(f'unmatched identities: {difference}')


def digest(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f'not a regular input: {path}')
    before = path.stat()
    with path.open('rb') as stream:
        value = hashlib.file_digest(stream, 'sha256').hexdigest()
    after = path.stat()
    if (before.st_ino, before.st_size, before.st_mtime_ns) != (
            after.st_ino, after.st_size, after.st_mtime_ns):
        raise ValueError(f'input changed during inventory: {path}')
    return value


def files(root):
    result = {}
    for path in sorted(root.rglob('*')):
        if path.is_symlink():
            raise ValueError(f'link in inventory: {path}')
        if not path.is_dir():
            result[str(path.relative_to(root))] = digest(path)
    return result


def read_document(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f'not a regular document: {path}')
    raw = path.read_bytes()
    return tomllib.loads(raw.decode()), hashlib.sha256(raw).hexdigest()


def resolve_layers(folder, model, source):
    manifest, revision = read_document(folder / 'manifest.toml')
    if manifest['package_version'] != 1 or manifest['machine_id'] != model['machine_id']:
        raise ValueError(f'wrong manifest in {folder}')
    hashes = manifest['files']
    reconcile(['machine.toml', 'geometry.toml', 'collision.toml'], list(hashes))
    if hashes['machine.toml'] != source:
        raise ValueError(f'stale machine.toml in {folder}')
    links = model['tree']['links']
    for name, field in [('geometry.toml', 'visual'), ('collision.toml', 'collision')]:
        layer, fingerprint = read_document(folder / name)
        if layer['schema_version'] != 1 or hashes[name] != fingerprint:
            raise ValueError(f'invalid {name} in {folder}')
        reconcile([link['link_id'] for link in links], list(layer['links']))
        for link in links:
            entries = layer['links'][link['link_id']]
            if field in link or not isinstance(entries, list):
                raise ValueError(f'ambiguous {field} in {folder}')
            link[field] = entries
    for name, asset in manifest.get('dependencies', {}).items():
        path = folder / name
        if (not name or Path(name).is_absolute() or '..' in Path(name).parts
                or not path.resolve().is_relative_to(folder.resolve())
                or digest(path) != asset['sha256'] or path.stat().st_size != asset['size']):
            raise ValueError(f'invalid dependency: {name}')
    return revision


def definition(path, expected):
    model, source = read_document(path)
    if model['machine_id'] != expected:
        raise ValueError(f'wrong identity in {path}')
    if model['schema_version'] == 3:
        source = resolve_layers(path.parent, model, source)
    elif model['schema_version'] not in (1, 2):
        raise ValueError(f'unsupported schema: {path}')
    links = model['tree']['links']
    return dict(id=expected, source=source, parsed=model,
                schema=model['schema_version'], design='design' in model,
                links=[dict(id=x['link_id'], visuals=len(x.get('visual', [])),
                            collisions=len(x.get('collision', []))) for x in links],
                features={key: len(model[key]) for key in
                          ('axes', 'actuators', 'tools', 'peripherals', 'inputs', 'endstops',
                           'probes', 'workholding', 'cameras', 'processes') if key in model},
                structural='read', behaviour='unverified', performance='unverified')


def templates(root=ROOT):
    config = root / 'crates/bench_config'
    registry = (config / 'src/machine_templates.rs').read_text()
    ids = re.findall(r'^\s*template_id:\s*"([^"]+)"', registry, re.M)
    folders = config / 'templates'
    reconcile(ids, [p.name for p in folders.iterdir() if p.is_dir()])
    reconcile([key + '/machine.toml' for key in ids],
              [str(p.relative_to(folders)) for p in folders.rglob('machine.toml')])
    products = tomllib.loads((root / 'crates/bench_workshop/catalogue/machines.toml').read_text())['family']
    grouped = {key: [] for key in ids}
    seen = set()
    for product in products:
        key = product['id']
        if key in seen or product['template'] not in grouped:
            raise ValueError(f'duplicate or unresolved shop machine: {key}')
        seen.add(key)
        grouped[product['template']].append(key)
    for key in sorted(ids):
        folder = folders / key
        record = definition(folder / 'machine.toml', key)
        yield dict(record, products=grouped[key], files=files(folder))


def installation(root):
    if not root.is_dir():
        raise FileNotFoundError(root)
    machines = root / 'machines'
    paths = sorted(machines.glob('*.toml')) + sorted(machines.glob('*/machine.toml'))
    records = [definition(p, p.stem if p.parent == machines else p.parent.name) for p in paths]
    ids = [row['id'] for row in records]
    reconcile(ids, set(ids))
    boards = {}
    for path in sorted((root / 'fleet').glob('*/board.toml')):
        board = tomllib.loads(path.read_text())
        key = path.parent.name
        if key != board['board_id'] or board['machine_id'] not in ids:
            raise ValueError(f'unresolved board binding: {path}')
        image = path.parent / 'sd.img'
        folder = path.parent / 'sd'
        boards[key] = dict(machine=board['machine_id'], config=digest(path),
                           mode=board['sd']['kind'], card=files(folder) if folder.is_dir() else None,
                           image=digest(image) if image.exists() else None)
    placements = []
    for path in sorted((root / 'workshops').glob('*.toml')):
        for key, item in tomllib.loads(path.read_text()).get('items', {}).items():
            kind = item.get('kind')
            if isinstance(kind, dict) and 'machine' in kind:
                machine = kind['machine']
                placements.append(dict(workshop=path.stem, item=key, product=item['catalogue_id'],
                                       machine=machine['machine_id'], boards=machine['board_ids']))
    journals = root / 'journals'
    sessions = {}
    for path in sorted(journals.rglob('*')):
        if path.is_symlink():
            raise ValueError(f'linked journal: {path}')
        if path.is_file():
            stat = path.stat()
            sessions[str(path.relative_to(journals))] = dict(bytes=stat.st_size, modified_ns=stat.st_mtime_ns)
    return dict(machines=records, boards=boards, placements=placements, journal_metadata=sessions,
                metadata={p.name: digest(p) for p in machines.glob('*.meta.json')},
                settings={p.name: digest(p) for p in root.glob('*.toml')},
                dependencies={k: files(root / k) if (root / k).is_dir() else None
                              for k in ('tools', 'materials', 'meshes', 'workshops', 'workshop_parts')})
