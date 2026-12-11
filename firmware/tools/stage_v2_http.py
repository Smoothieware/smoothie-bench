#!/usr/bin/env python3
"""Stage the native-width V2 HTTP service adaptation without editing firmware."""
import argparse
import hashlib
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source
    if source.name == 'services' and source.parent.name == 'network' and source.parent.parent.name == 'Hal':
        protected = source.parent.parent.parent
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = (source / 'FreeRTOS_HTTP_server.c').read_bytes()
    text = raw.decode()
    old = '    unsigned int olen;\n    mbedtls_base64_encode(NULL, 0, &olen, sha1sum, 20);'
    new = '    size_t olen;\n    mbedtls_base64_encode(NULL, 0, &olen, sha1sum, 20);'
    if text.count(old) != 1:
        raise ValueError('unsupported firmware HTTP layout')
    text = text.replace(old, new)
    websocket_close = ('    if(pxClient->bits.bWebSocket != 0) {\n'
                       '        delete_websocket_handler(pxClient);\n'
                       '        pxClient->bits.bWebSocket= 0;\n    }\n')
    before_socket = '    /* This HTTP client stops, close / release all resources. */\n'
    if text.count(websocket_close) != 1 or text.count(before_socket) != 1:
        raise ValueError('unsupported firmware HTTP client teardown layout')
    text = text.replace(websocket_close, '')
    text = text.replace(before_socket, before_socket + websocket_close)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    output.mkdir(parents=True)
    (output / 'FreeRTOS_HTTP_server.c').write_text(text)
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
