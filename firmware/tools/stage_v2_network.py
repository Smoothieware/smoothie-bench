#!/usr/bin/env python3
"""Stage the host network-identity adaptation without editing firmware inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import re

START = 'extern "C" int setup_network_hal();'
INIT = '    if(!FreeRTOS_IPInit( ucIPAddress, ucNetMask, ucGatewayAddress, ucDNSServerAddress, ucMACAddress ) ) {'
UPDATE = 'bool Network::update_cmd( std::string& params, OutputStream& os )'
UPDATE_HASH = 'e2390ef895fa14176d46df540afbac60edb4d268a775df2d4d898d581b41bfde'


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError('unsupported firmware network layout')
    return text.replace(old, new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source
    if (source.name, source.parent.name, source.parent.parent.name, source.parent.parent.parent.name) == ('network', 'utils', 'modules', 'src'):
        protected = source.parent.parent.parent.parent
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside the firmware source tree')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = (source / 'Network.cpp').read_bytes()
    staged = replace_once(raw.decode(), START,
                          START + '\nextern "C" bool v2_host_network_mac(uint8_t *);')
    staged = replace_once(staged, INIT,
                          '    if(!v2_host_network_mac(ucMACAddress)) {\n'
                          '        printf("ERROR: invalid host network identity\\n");\n'
                          '        return false;\n'
                          '    }\n' + INIT)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    pattern = '^' + re.escape(UPDATE) + r'\n\{.*?^\}'
    matches = re.findall(pattern, staged, re.M | re.S)
    if len(matches) != 1 or digest(matches[0].encode()) != UPDATE_HASH:
        raise ValueError('unsupported firmware update command')
    safe_update = (UPDATE + '\n{\n    (void)params;\n'
                   '    os.printf("ERROR: firmware update is unsupported by the host simulator\\n");\n'
                   '    return true;\n}')
    staged = re.sub(pattern, lambda _: safe_update, staged, flags=re.M | re.S)
    manifest = {'firmware': digest(raw), 'stager': digest(Path(__file__).read_bytes())}
    output.mkdir(parents=True)
    (output / 'Network.cpp').write_text(staged)
    (output / 'inputs.json').write_text(json.dumps(manifest, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
