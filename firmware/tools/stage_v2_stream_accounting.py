#!/usr/bin/env python3
"""Stage queued-work accounting for the experimental native firmware stream."""
import argparse
import hashlib
import json
from pathlib import Path


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError('unsupported firmware stream accounting layout')
    return text.replace(old, new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent.parent if source.name == 'libs' and source.parent.name == 'src' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    inputs = {name: (source / name).read_bytes() for name in ('OutputStream.h', 'OutputStream.cpp', 'MessageQueue.cpp')}
    header = inputs['OutputStream.h'].decode()
    # Default and ostream-backed streams bypass the out-of-line constructor.
    constructor_flags = 'usb_flag= closed= uploading= false; clear_flags();'
    if header.count(constructor_flags) != 2:
        raise ValueError('unsupported firmware output-stream constructor layout')
    header = header.replace(constructor_flags,
                            'usb_flag= closed= uploading= stop_request= false; clear_flags();')
    header = replace_once(header, '#include <functional>', '#include <functional>\n#include <atomic>')
    header = replace_once(header, 'append_nl= prepend_ok= no_response= done= false;',
                          'append_nl= prepend_ok= no_response= false; done.store(false);')
    header = replace_once(header, 'void set_done() { done= true; }', 'void set_done() { done.store(true); }')
    header = replace_once(header, 'bool is_done() const { return done; }',
                          'bool is_done() const { return pending_work.load() == 0 && done.load(); }\n'
                          '    void retain_reference() { references.fetch_add(1); }\n'
                          '    void retain_work() { references.fetch_add(1); pending_work.fetch_add(1); }\n'
                          '    void release_work() { pending_work.fetch_sub(1); release_reference(); }\n'
                          '    // Only heap-allocated connection streams can transfer their owner here.\n'
                          '    void retire() { set_closed(); release_reference(); }\n'
                          '    void release_reference() { if(references.fetch_sub(1) == 1) delete this; }')
    header = replace_once(header, '\tvoid *xWriteMutex;',
                          '    std::atomic<unsigned> references{1};\n'
                          '    std::atomic<unsigned> pending_work{0};\n'
                          '    std::atomic<bool> done{false};\n'
                          '    std::atomic<bool> closed{false};\n\tvoid *xWriteMutex;')
    header = replace_once(header, '\t\tbool done:1;\n', '')
    header = replace_once(header, '    \tbool closed:1;\n', '')
    header = replace_once(header, 'void set_closed(bool flg=true) { closed= flg; }',
                          'void set_closed(bool flg=true);')
    header = replace_once(header, 'bool is_closed() const { return closed; }',
                          'bool is_closed() const { return closed.load(); }')
    stream = inputs['OutputStream.cpp'].decode()
    stream = replace_once(stream, '\txWriteMutex = xSemaphoreCreateMutex();',
                          '\txWriteMutex = xSemaphoreCreateMutex();\n\tconfigASSERT(xWriteMutex != nullptr);')
    stream = replace_once(stream, 'int OutputStream::write(const char *buffer, size_t size)\n{',
                          'void OutputStream::set_closed(bool flg)\n{\n'
                          '    if(xWriteMutex != nullptr) xSemaphoreTake(xWriteMutex, portMAX_DELAY);\n'
                          '    closed.store(flg);\n'
                          '    if(xWriteMutex != nullptr) xSemaphoreGive(xWriteMutex);\n}\n\n'
                          'int OutputStream::write(const char *buffer, size_t size)\n{')
    old_write = ('\tif(os == nullptr || closed) return 0;\n'
                 '\tif(xWriteMutex != nullptr)\n\t\txSemaphoreTake(xWriteMutex, portMAX_DELAY);')
    new_write = ('\tif(os == nullptr) return 0;\n'
                 '\tif(xWriteMutex != nullptr)\n\t\txSemaphoreTake(xWriteMutex, portMAX_DELAY);\n'
                 '\tif(closed.load()) {\n'
                 '\t\tif(xWriteMutex != nullptr) xSemaphoreGive(xWriteMutex);\n'
                 '\t\treturn 0;\n\t}')
    stream = replace_once(stream, old_write, new_write)
    old_printf = ('\tif(os == nullptr || closed) return 0;\n\n'
                  '    if(xWriteMutex != nullptr)\n        xSemaphoreTake(xWriteMutex, portMAX_DELAY);')
    new_printf = ('\tif(os == nullptr) return 0;\n\n'
                  '    if(xWriteMutex != nullptr)\n        xSemaphoreTake(xWriteMutex, portMAX_DELAY);\n'
                  '    if(closed.load()) {\n'
                  '        if(xWriteMutex != nullptr) xSemaphoreGive(xWriteMutex);\n'
                  '        return 0;\n    }')
    stream = replace_once(stream, old_printf, new_printf)
    stream = replace_once(stream, 'if(!parent->closed && len > 0)', 'if(!parent->closed.load() && len > 0)')
    # sync() is already inside the write mutex; re-entering set_closed deadlocks.
    stream = replace_once(stream, 'parent->set_closed();', 'parent->closed.store(true);')
    queue = inputs['MessageQueue.cpp'].decode()
    queue = replace_once(queue, '\tmsg_buffer.pos= pos;', '\tmsg_buffer.pos= pos;\n    pos->retain_work();')
    queue = replace_once(queue, '    return r == pdTRUE;',
                         '    if (r != pdTRUE) pos->release_work();\n    return r == pdTRUE;')
    output.mkdir(parents=True)
    (output / 'OutputStream.h').write_text(header)
    (output / 'OutputStream.cpp').write_text(stream)
    (output / 'MessageQueue.cpp').write_text(queue)
    digest = lambda data: hashlib.sha256(data).hexdigest()
    (output / 'inputs.json').write_text(json.dumps({
        **{name: digest(data) for name, data in inputs.items()},
        'stager': digest(Path(__file__).read_bytes()),
    }, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
