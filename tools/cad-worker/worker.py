"""Run native geometry conversion with read-only dependencies and no network."""
from hashlib import file_digest, sha256
from importlib.util import find_spec
import json
import re
from pathlib import Path
from shutil import copyfile
import subprocess
import sys
import tempfile
from detail import LEVELS

DISPLAYS = tuple('cache/' + name for name in LEVELS)


def sandbox(output, source=None):
    library = Path(find_spec('OCP').origin).parent.parent
    mesh = find_spec('trimesh')
    runtime = Path(sys.base_prefix)
    return [
        'bwrap', '--unshare-all', '--die-with-parent', '--new-session', '--clearenv',
        '--ro-bind', '/usr', '/usr', '--symlink', 'usr/lib', '/lib',
        '--symlink', 'usr/lib64', '/lib64', '--dev', '/dev', '--proc', '/proc',
        '--ro-bind', str(runtime), '/runtime', '--ro-bind', str(library), '/deps',
        *(['--ro-bind', str(Path(mesh.origin).parent.parent), '/mesh'] if mesh else []),
        '--ro-bind', str(Path(__file__).resolve().parent), '/worker',
        *(['--ro-bind', str(source), '/input.step'] if source else []),
        '--bind', str(output), '/output', '--chdir', '/output',
        '--setenv', 'LD_LIBRARY_PATH', '/runtime/lib',
        '--setenv', 'PYTHONPATH', '/deps:/mesh', '--setenv', 'TMPDIR', '/output',
        '--setenv', 'OPENBLAS_NUM_THREADS', '1',
        '/runtime/bin/python3', '-B', '-S', '/worker/convert.py',
    ]


def run_worker(output, request, source=None):
    result = subprocess.run(sandbox(output, source), input=request, timeout=180,
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, check=False)
    if result.returncode:
        raise ValueError(result.stderr.decode(errors='replace')[-2000:] or f'worker exit {result.returncode}')


def generate(links, frames, dest):
    if dest.exists() or dest.is_symlink():
        raise FileExistsError(dest)
    if set(links) != set(frames):
        raise ValueError('link poses must cover exactly the source links')
    count = sum(map(len, links.values()))
    if not 0 < count <= 10000:
        raise ValueError('expected 1 to 10000 occurrences')
    request = json.dumps(dict(version=1, links=links, frames=frames), sort_keys=True,
                         allow_nan=False).encode()
    return construct_request(request, dest, count)


def from_recipe(recipe, frames, dest, models=None):
    if dest.exists() or dest.is_symlink():
        raise FileExistsError(dest)
    request = json.dumps(dict(version=1, action='recipe', recipe=recipe, frames=frames),
                         sort_keys=True, allow_nan=False).encode()
    pins = {part['sha256'] for part in recipe['parts'] if part['operation'] == 'import_step'}
    if not pins:
        return construct_request(request, dest, None)
    if not models or models.is_symlink() or not models.is_dir() or len(pins) > 256:
        raise ValueError('expected models folder with at most 256 STEP sources')
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        inputs = Path(tmp)
        remaining = 128 << 20
        for pin in sorted(pins):
            if not re.fullmatch('[a-f0-9]{64}', pin):
                raise ValueError('invalid STEP source digest')
            source = models / (pin + '.step')
            if source.is_symlink() or not source.is_file() or source.stat().st_size > remaining:
                raise ValueError(f'missing or oversized STEP source {pin}')
            with source.open('rb') as stream:
                data = stream.read(remaining + 1)
            remaining -= len(data)
            if remaining < 0 or sha256(data).hexdigest() != pin:
                raise ValueError(f'changed STEP source {pin}')
            (inputs / source.name).write_bytes(data)
        return construct_request(request, dest, None, inputs)


def construct_request(request, dest, count, inputs=None):
    if len(request) > 16 * 1024 * 1024:
        raise ValueError('excessive construction input')
    with tempfile.TemporaryDirectory(dir=dest.parent) as folder:
        output = Path(folder)
        run_worker(output, request, inputs)
        if count is None:
            count = int((output / 'count').read_text())
        hashes = {}
        for name in ('assembly.step', 'assembly.map.toml', *DISPLAYS):
            path = output / name
            if path.is_symlink() or not path.is_file() or path.stat().st_size == 0:
                raise ValueError(f'invalid worker output: {name}')
            hashes[name] = stream_hash(path)
        report = dict(type='artifact', source=sha256(request).hexdigest(), files=hashes,
                      occurrences=count, path=str(dest))
        dest.mkdir()
        (dest / 'cache').mkdir()
        for name in hashes:
            (dest / name).hardlink_to(output / name)
        if inputs:
            (dest / 'models').mkdir()
            for source in inputs.iterdir():
                target = dest / 'models' / source.name
                target.hardlink_to(source)
                hashes['models/' + source.name] = file_hash(target)
        return report


def stream_hash(path):
    with path.open('rb') as stream:
        return file_digest(stream, sha256).hexdigest()


def file_hash(path):
    if path.is_symlink() or not path.is_file() or not 0 < path.stat().st_size <= 256 << 20:
        raise ValueError(f'not a bounded regular file: {path}')
    return stream_hash(path)


def resolve(links, frames, root, master=None):
    """Keep immutable source revisions. Rebuild only a missing or damaged display cache."""
    from fcntl import flock, LOCK_EX
    if master is not None and (links or frames):
        raise ValueError('imported assemblies require explicit mapping before composition')
    if not root.is_dir() or root.is_symlink():
        raise ValueError('expected a private revision directory')
    inputs = {name: file_hash(Path(__file__).with_name(name))
              for name in ('geometry.py', 'exchange.py', 'convert.py', 'bindings.py', 'detail.py', 'requirements.txt')}
    original = file_hash(master) if master is not None else None
    content = json.dumps([inputs, links, frames, original], sort_keys=True, allow_nan=False)
    key = sha256(content.encode()).hexdigest()
    dest = root / key
    with (root / '.generation.lock').open('a') as lock:
        flock(lock, LOCK_EX)
        return resolve_locked(links, frames, dest, master, original)


def resolve_locked(links, frames, dest, master, original):
    record = dest / 'generation.json'
    if dest.is_symlink() or (dest / 'cache').is_symlink() or record.is_symlink():
        raise ValueError('unexpected revision link')
    if not dest.exists():
        with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
            stage = Path(tmp) / 'revision'
            if master is None:
                report = generate(links, frames, stage)
                report.update(action='construct', path=str(dest))
            else:
                stage.mkdir()
                (stage / 'cache').mkdir()
                step = stage / 'assembly.step'
                copyfile(master, step)
                if file_hash(step) != original:
                    raise ValueError('import changed while reading')
                report = dict(type='artifact', action='tessellate', path=str(dest),
                              files={'assembly.step': original})
                rebuild_display(stage, report)
            report['revision'] = dest.name
            (stage / record.name).write_text(json.dumps(report, sort_keys=True))
            stage.rename(dest)
            return report
    report = json.loads(record.read_text())
    if report['revision'] != dest.name:
        raise ValueError('revision identity mismatch')
    step = dest / 'assembly.step'
    expected = report['files']['assembly.step']
    if master is None and file_hash(dest / 'assembly.map.toml') != report['files']['assembly.map.toml']:
        raise ValueError('assembly map changed outside conversion')
    if not step.exists() and not step.is_symlink():
        # A missing output can be recovered. An externally modified one must
        # survive untouched, even if it appears during the conversion.
        with tempfile.TemporaryDirectory(dir=dest) as tmp:
            stage = Path(tmp)
            if master is None:
                fresh = stage / 'revision'
                result = generate(links, frames, fresh)
                if result['source'] != report['source']:
                    raise ValueError('geometry changed since generation')
                step.hardlink_to(fresh / 'assembly.step')
                (fresh / 'assembly.map.toml').replace(dest / 'assembly.map.toml')
                (dest / 'cache').mkdir(exist_ok=True)
                for name in DISPLAYS:
                    (fresh / name).replace(dest / name)
                report.update(files=result['files'], action='construct')
            else:
                copy = stage / 'assembly.step'
                copyfile(master, copy)
                if file_hash(copy) != original or expected != original:
                    raise ValueError('original does not match the preserved assembly')
                step.hardlink_to(copy)
                rebuild_display(dest, report)
                report.update(action='restore')
            staged = stage / record.name
            staged.write_text(json.dumps(report, sort_keys=True))
            staged.replace(record)
            return report
    if file_hash(step) != expected or (original is not None and expected != original):
        raise ValueError('STEP changed outside conversion, preserve it for review')
    if all((dest / name).is_file() and (dest / name).stat().st_size
           and file_hash(dest / name) == report['files'].get(name) for name in DISPLAYS):
        return dict(report, action='reuse', path=str(dest))
    report.update(action='tessellate', path=str(dest))
    rebuild_display(dest, report, links)
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        staged = Path(tmp) / record.name
        staged.write_text(json.dumps(report, sort_keys=True))
        staged.replace(record)
    return report


def rebuild_display(dest, report, links=None):
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        stage = Path(tmp)
        request = json.dumps(dict(version=1, action='tessellate', links=links), allow_nan=False).encode()
        run_worker(stage, request, dest / 'assembly.step')
        hashes = {'cache/' + name: file_hash(stage / name) for name in LEVELS}
        (dest / 'cache').mkdir(exist_ok=True)
        for name in LEVELS:
            (stage / name).replace(dest / 'cache' / name)
        report['files'].update(hashes)


def import_mesh(source, dest, unit=None, assets=()):
    kind = source.suffix.lower().lstrip('.')
    if kind not in ('glb', 'obj', 'stl', '3mf'):
        raise ValueError('unsupported mesh format')
    if kind in ('obj', 'stl') and unit not in ('mm', 'cm', 'm', 'in'):
        raise ValueError('explicit source units required')
    if source.stat().st_size > 50 << 20:
        raise ValueError('source exceeds 50 MiB')
    if assets and (kind != 'obj' or len(assets) > 256):
        raise ValueError('only OBJ accepts up to 256 sidecars')
    if dest.exists() or dest.is_symlink():
        raise FileExistsError(dest)
    original = file_hash(source)
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        stage = Path(tmp)
        models = stage / 'models'
        models.mkdir()
        copy = models / source.name
        copyfile(source, copy)
        if file_hash(copy) != original:
            raise ValueError('source changed while reading')
        cache = stage / 'cache'
        cache.mkdir()
        from wavefront import local_name
        pins = {}
        remaining = (50 << 20) - copy.stat().st_size
        for asset in assets:
            relative = local_name(asset.relative_to(source.parent).as_posix())
            if (not asset.resolve().is_relative_to(source.parent.resolve()) or asset.is_symlink()
                    or not asset.is_file() or asset.stat().st_size > remaining
                    or asset.suffix.lower() not in ('.mtl', '.png', '.jpg', '.jpeg')):
                raise ValueError(f'unsafe or oversized OBJ asset: {relative}')
            target = models / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            with asset.open('rb') as stream, target.open('xb') as writer:
                writer.write(stream.read(remaining + 1))
            remaining -= target.stat().st_size
            if remaining < 0:
                raise ValueError('OBJ assets exceed 50 MiB')
            pins[relative] = file_hash(target)
        request = json.dumps(dict(version=1, action='mesh', kind=kind, unit=unit,
                                  name=source.name, assets=list(pins))).encode()
        run_worker(cache, request, models)
        report = json.loads((cache / 'inspection.json').read_text())
        report.update(type='artifact', source=original, path=str(dest), assets=pins,
                      display=file_hash(cache / 'assembly.glb'))
        dest.mkdir()
        models.rename(dest / 'models')
        cache.rename(dest / 'cache')
        return report
