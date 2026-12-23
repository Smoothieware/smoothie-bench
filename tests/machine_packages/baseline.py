"""Compare release machine poses with independently reloaded packages."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from discovery import ROOT, definition, digest, reconcile
from run import inventory


def population(snapshot):
    for group, records in [('templates', snapshot['templates']),
                           ('installed', snapshot['installed']['machines'])]:
        for record in records:
            yield group, record['id'], record['source']


def verify(snapshot, rows, binary):
    expected = list(population(snapshot))
    if not expected:
        raise ValueError('empty inventory')
    reconcile(expected, [(r['group'], r['machine'], r['source']) for r in rows])
    for row in rows:
        if (row['binary'] != binary or not row['expected'] or row['expected'] != row['actual']
                or (row['scenario'], row['consumer'], row['mode']) != ('initial', 'cli', 'offline')):
            raise ValueError(f"unmatched pose or inputs for {row['machine']}")
    return len(expected)


def check_template_inputs(folder, expected, rows):
    """Bind derived packages to the inventory used by downstream comparisons."""
    entries = [r for r in rows if r['group'] == 'templates']
    reconcile(list(expected), [r['machine'] for r in entries])
    for row in entries:
        key = row['machine']
        manifest = folder / ('templates-' + key) / 'manifest.toml'
        if (row.get('verdict') != 'pass' or row['source'] != expected[key]
                or row.get('package') != digest(manifest)):
            raise ValueError(f'stale package or baseline for {key}')


def compare(cli, snapshot, root, output):
    binary = digest(cli)
    output.mkdir()
    with (output / 'inventory.json').open('x') as stream:
        json.dump(snapshot, stream, sort_keys=True)
    with (output / 'initial.jsonl').open('x') as log:
        for group, key, fingerprint in population(snapshot):
            source = (ROOT / 'crates/bench_config/templates' / key / 'machine.toml'
                      if group == 'templates' else root / 'machines' / (key + '.toml'))
            if group == 'installed' and not source.exists():
                source = root / 'machines' / key / 'machine.toml'
            record = definition(source, key)
            if record['source'] != fingerprint:
                raise ValueError(f'changed source: {source}')
            original = source.parent if record['schema'] == 3 else source
            dest = output / (group + '-' + key)
            commands = []

            def package(*args):
                command = [str(cli), 'package', *map(str, args)]
                commands.append(command)
                return subprocess.check_output(command)

            package('split', original, dest)
            if json.loads(package('check', dest))['machine_id'] != key:
                raise ValueError(f'wrong identity: {dest}')
            poses = []
            for name, path in [('original', original), ('resolved', dest)]:
                data = package('pose', path)
                if json.loads(data)['machine'] != key:
                    raise ValueError(f'wrong pose: {path}')
                evidence = output / (dest.name + '.' + name + '.json')
                with evidence.open('xb') as pose:
                    pose.write(data)
                poses.append(hashlib.sha256(data).hexdigest())
            if definition(source, key)['source'] != fingerprint:
                raise ValueError(f'changed source: {source}')
            row = dict(type='result', group=group, machine=key, source=fingerprint, binary=binary,
                       package=digest(dest / 'manifest.toml'),
                       mode='offline', scenario='initial', consumer='cli', commands=commands,
                       expected=poses[0], actual=poses[1], path=str(dest),
                       verdict='pass' if poses[0] == poses[1] else 'pose mismatch')
            print(json.dumps(row), file=log, flush=True)
    with (output / 'initial.jsonl').open() as stream:
        return verify(snapshot, [json.loads(line) for line in stream], digest(cli))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ('cli', 'root', 'output'):
        parser.add_argument('--' + option, type=Path, required=True)
    args = parser.parse_args()
    try:
        if args.output.resolve().is_relative_to(args.root.resolve()):
            raise ValueError('use a new scratch directory outside the installation')
        count = compare(args.cli, inventory(args.root), args.root, args.output)
        print(json.dumps(dict(type='summary', passed=count, path=str(args.output))))
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        print(json.dumps(dict(type='error', message=str(error))))
        raise SystemExit(1)
