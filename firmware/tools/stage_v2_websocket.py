#!/usr/bin/env python3
"""Stage a fail-closed WebSocket send-loop adaptation without editing firmware."""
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
    if source.name == 'src' and source.parent.name == 'network' and source.parent.parent.name == 'Hal':
        protected = source.parent.parent.parent
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = (source / 'web_socket.cpp').read_bytes()
    text = raw.decode()
    old = '        if(n < 0) {\n            // we got an error\n            printf("websocket send_all: error writing: %ld\\n", n);'
    new = '        if(n <= 0) {\n            // No progress cannot complete the pending frame.\n            printf("websocket send_all: error writing: %ld\\n", n);'
    if text.count(old) != 1:
        raise ValueError('unsupported firmware websocket layout')
    close_frame = 'static const char endbuf[] = {0x88, 0x02, 0x03, 0xe8};'
    if text.count(close_frame) != 1:
        raise ValueError('unsupported firmware websocket close frame')
    text = text.replace(close_frame, 'static const char endbuf[] = "\\x88\\x02\\x03\\xe8";')
    # The string literal adds a terminator; only the four frame bytes are sent.
    if text.count('send_all(state.conn, endbuf, sizeof(endbuf))') != 3:
        raise ValueError('unsupported firmware websocket close-frame sends')
    text = text.replace('send_all(state.conn, endbuf, sizeof(endbuf))',
                        'send_all(state.conn, endbuf, sizeof(endbuf) - 1)')
    include = '#include "OutputStream.h"'
    upload = 'state.fp = fopen(state.line, "wb");'
    if text.count(include) != 1 or text.count(upload) != 1:
        raise ValueError('unsupported firmware websocket upload layout')
    text = text.replace(include, include + '\n#include "v2_sd_stdio.h"')
    text = text.replace(upload, 'state.fp = v2_sd_fopen(state.line, "wb");')
    old_delete = ('                if(!ws->os->is_done()) {\n'
                  '                    printf("delete_websocket_handler: WARNING outputstream is not done yet: %p\\n", ws);\n'
                  '                    // TODO we need to delay this\n'
                  '                }\n                delete ws->os;')
    if text.count(old_delete) != 1:
        raise ValueError('unsupported firmware websocket teardown layout')
    text = text.replace(old_delete, '                ws->os->retire();')
    # A TCP receive can contain several complete WebSocket frames. The server
    # otherwise waits up to five seconds before processing each buffered frame.
    # Read the socket once per work cycle, then drain only already buffered data.
    for name in ('handle_upload', 'handle_command'):
        signature = ('static BaseType_t ' + name + '(HTTPClient_t *pclient, WebSocketState' +
                     ('& state)' if name == 'handle_upload' else ' & state)'))
        if text.count(signature) != 1:
            raise ValueError('unsupported firmware websocket handler signature')
        text = text.replace(signature, signature[:-1] + ', bool read_socket)')
    read_condition = 'if((FreeRTOS_FD_ISSET(state.conn, pclient->pxParent->xSocketSet) & (eSELECT_READ | eSELECT_EXCEPT)) != 0) {'
    if text.count(read_condition) != 2:
        raise ValueError('unsupported firmware websocket receive layout')
    text = text.replace(read_condition, read_condition.replace('if((', 'if(read_socket && (', 1))
    work = '''    if(ws->is_command) {
        return handle_command(pclient, *ws);

    } else {
        return handle_upload(pclient, *ws);
    }
    return -1;'''
    drain = '''    BaseType_t result = ws->is_command ? handle_command(pclient, *ws, true)
                                            : handle_upload(pclient, *ws, true);
    while(result >= 0 && !ws->data.empty()) {
        const auto before = ws->data.size();
        result = ws->is_command ? handle_command(pclient, *ws, false)
                                : handle_upload(pclient, *ws, false);
        if(ws->data.size() >= before) break; // Incomplete frame: await more input.
    }
    return result;'''
    if text.count(work) != 1:
        raise ValueError('unsupported firmware websocket work layout')
    text = text.replace(work, drain)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    output.mkdir(parents=True)
    (output / 'web_socket.cpp').write_text(text.replace(old, new))
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
