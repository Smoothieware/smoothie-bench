"""Isolated HTTP definition exchange. Never start a board or open a live root."""
import argparse
from contextlib import contextmanager
import hashlib
import io
import json
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import urllib.error
import urllib.request
import zipfile

from discovery import digest, reconcile, templates
from baseline import check_template_inputs


@contextmanager
def serve(binary, root, ui=None):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    command = [binary, '--bind', '127.0.0.1', '--port', str(port), '--config', root / 'settings.toml',
               '--data-dir', root, '--render', 'off']
    command.extend(['--ui-dir', ui] if ui else ['--no-ui'])
    with subprocess.Popen(command, cwd=root, stderr=subprocess.PIPE, text=True) as process:
        try:
            url = f'http://127.0.0.1:{port}'
            for line in process.stderr:
                if f'API listening on {url} ' in line:
                    break
            else:
                raise RuntimeError(f'server failed to start: {line if "line" in locals() else process.wait()}')
            yield url + '/api/v1/machines'
        finally:
            process.terminate()
            try:
                process.wait(timeout=15)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                raise


def request(url, upload=None):
    req = urllib.request.Request(url)
    if upload is not None:
        boundary = secrets.token_hex(16)
        req.add_header('Content-Type', 'multipart/form-data; boundary=' + boundary)
        req.data = (f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="machine.zip"'
                    '\r\n\r\n').encode() + upload + f'\r\n--{boundary}--\r\n'.encode()
    try:
        with urllib.request.urlopen(req, timeout=60) as response:
            return response.read()
    except urllib.error.HTTPError as error:
        raise ValueError(f'{url} HTTP {error.code}: {error.read(512)!r}') from error


def members(data):
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        files = {path: hashlib.sha256(archive.read(path)).hexdigest() for path in archive.namelist()}
    if not {'manifest.toml', 'geometry.toml', 'machine.toml', 'collision.toml'} <= files.keys():
        raise ValueError('incomplete exported package')
    if any(name.startswith('cache/') for name in files):
        raise ValueError('cache leaked into export')
    return files


def run(args):
    expected = {r['id']: r['source'] for r in templates()}
    source = args.baseline.resolve()
    with (source / 'initial.jsonl').open() as stream:
        rows = [json.loads(line) for line in stream]
    check_template_inputs(source, expected, rows)
    output = args.output.resolve()
    output.mkdir()
    original, clean = output / 'original', output / 'clean'
    clean.mkdir()
    machines = original / 'machines'
    machines.mkdir(parents=True)
    for key in expected:
        package = source / ('templates-' + key)
        dest = machines / key
        dest.mkdir()
        for name in ('manifest.toml', 'machine.toml', 'geometry.toml', 'collision.toml'):
            (dest / name).write_bytes((package / name).read_bytes())
        if digest(dest / 'manifest.toml') != next(r['package'] for r in rows
                if r['group'] == 'templates' and r['machine'] == key):
            raise ValueError(f'package changed while copying {key}')
    binary = args.server.resolve()
    fingerprint = digest(binary)
    with serve(binary, original) as a, serve(binary, clean) as b, (output / 'results.jsonl').open('x') as log:
        reconcile(list(expected), [t['template_id'] for t in json.loads(request(a + '/templates'))['items']])
        reconcile(list(expected), [m['id'] for m in json.loads(request(a))['items']])
        reconcile([], [m['id'] for m in json.loads(request(b))['items']])
        failures = 0
        for key in expected:
            row = dict(type='result', machine=key, source=expected[key], server=fingerprint, mode='offline',
                       consumer='http', scenario='definition_exchange')
            try:
                first, second = a + '/' + key, b + '/' + key
                model = json.loads(request(first))
                data = request(first + '/bundle')
                row['files'] = members(data)
                preview = json.loads(request(b + '/import/preview', data))
                if preview['exists'] or preview['machine_id'] != key:
                    raise ValueError('unexpected preview')
                response = json.loads(request(b + '/import', data))
                if response['collisions'] or response['machine_id'] != key:
                    raise ValueError('unexpected collision or remapping')
                if model != json.loads(request(second)):
                    raise ValueError('resolved definition changed')
                if row['files'] != members(request(second + '/bundle')):
                    raise ValueError('re-export differs')
                row['verdict'] = 'pass'
            except (ValueError, KeyError, OSError, zipfile.BadZipFile) as exc:
                row.update(verdict='fail', reason=str(exc))
                failures += 1
            print(json.dumps(row), file=log, flush=True)
        print(json.dumps(dict(type='summary', path=str(output), total=len(expected), failures=failures)))
        return int(bool(failures))


if __name__ == '__main__':
    signal.signal(signal.SIGTERM, lambda *_: exit(143))
    parser = argparse.ArgumentParser(description=__doc__)
    for flag in ('server', 'baseline', 'output'):
        parser.add_argument('--' + flag, type=Path, required=True)
    raise SystemExit(run(parser.parse_args()))
