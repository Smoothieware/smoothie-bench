"""Private executable for the isolated construction job."""
import json
from hashlib import sha256
from bindings import write_map
from pathlib import Path
import resource
import sys

resource.setrlimit(resource.RLIMIT_AS, (4 << 30, 4 << 30))
resource.setrlimit(resource.RLIMIT_CPU, (150, 150))
resource.setrlimit(resource.RLIMIT_FSIZE, (256 << 20, 256 << 20))
resource.setrlimit(resource.RLIMIT_CORE, (0, 0))

from exchange import publish, read_step, display_levels

if __name__ == '__main__':
    request = sys.stdin.buffer.read()
    data = json.loads(request)
    if data['version'] != 1:
        raise ValueError('unsupported request version')
    if data.get('action') == 'mesh':
        from mesh_import import convert
        convert(data, Path('/input.step'), Path('/output'))
    elif data.get('action') == 'tessellate':
        display_levels(read_step(Path('/input.step')), Path('/output'), data.get('links'))
    elif data.get('action') == 'recipe':
        from recipe import build
        items = build(data['recipe'])
        links = {link: [] for link in data['frames']}
        for item in items:
            item['offset'] = {key: item[key] for key in ('translation', 'rotation_euler_deg')}
            links[item['link']].append(item)
        publish(links, Path('/output'), data['frames'])
        Path('/output/count').write_text(str(len(items)))
    else:
        links = data['links']
        publish(links, Path('/output'), data['frames'])
    if data.get('action') in (None, 'recipe'):
        root = Path('/output')
        write_map(root, links, sha256(request).hexdigest(),
                  sha256((root / 'assembly.step').read_bytes()).hexdigest())
