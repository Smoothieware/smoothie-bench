"""Generate offline CAD previews from embedded definitions and simulator pose records."""
import argparse
import json
from pathlib import Path
from bindings import inspect_scene
import tomllib

from worker import resolve


def read_poses(path):
    records = {}
    for line in path.read_text().splitlines():
        if line.startswith('{'):
            event = json.loads(line)
            if event.get('type') == 'pose':
                key = event['machine']
                if key in records:
                    raise ValueError(f'duplicate pose for {key}')
                records[key] = event['frames']
    return records


def verify(path, links):
    owners, stats = inspect_scene(path)
    expected = {f'{key}_{index}': key for key, entries in links.items() for index in range(len(entries))}
    if owners != expected:
        raise ValueError('occurrences or moving link assignments changed')
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--poses', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--machines', nargs='+', required=True)
    args = parser.parse_args()
    poses = read_poses(args.poses)
    root = Path(__file__).resolve().parents[2] / 'crates/bench_config/templates'
    known = {p.name for p in root.iterdir() if p.is_dir()}
    if not set(args.machines) <= known & poses.keys():
        parser.error('unknown template or missing pose')
    args.output.mkdir(exist_ok=True)
    failures = 0
    for key in args.machines:
        try:
            model = tomllib.loads((root / key / 'machine.toml').read_text())
            links = {link['link_id']: link.get('visual', []) for link in model['tree']['links']}
            dest = args.output / key
            dest.mkdir(exist_ok=True)
            report = resolve(links, poses[key], dest)
            stats = verify(Path(report['path']) / 'cache/assembly.glb', links)
            print(json.dumps(dict(report, machine=key, **stats)), flush=True)
        except (ValueError, KeyError, OSError) as exc:
            print(json.dumps(dict(type='error', machine=key, error=str(exc))), flush=True)
            failures += 1
    return int(bool(failures))


if __name__ == '__main__':
    raise SystemExit(main())
