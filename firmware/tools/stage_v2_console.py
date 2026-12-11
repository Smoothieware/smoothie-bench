#!/usr/bin/env python3
"""Adapt V2 console arguments and uploads for the native host."""
import argparse
import hashlib
import json
from pathlib import Path
import re


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent if source.name == 'src' and source.parent.name == 'Firmware' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside the firmware source tree')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = (source / 'Consoles.cpp').read_bytes()
    text = raw.decode()
    old = '    int inst = (int)param;'
    include = '#include <stdio.h>'
    if text.count(old) != 1 or text.count(include) != 1:
        raise ValueError('unsupported firmware console layout')
    text = text.replace(include, include + '\n#include <stdint.h>\n#include "v2_sd_stdio.h"\n#include "v2_sd_stream.h"')
    for stream_old, stream_new in (
        ('std::fstream fsin(', 'V2SdFileStream fsin('),
        ('std::fstream *fsout', 'V2SdFileStream *fsout'),
        ('new std::fstream(', 'new V2SdFileStream('),
    ):
        if text.count(stream_old) != 1:
            raise ValueError('unsupported firmware console stream layout')
        text = text.replace(stream_old, stream_new)
    upload = 'const char *upload_filename = line.substr(4).c_str();\n        upload_fp = fopen(upload_filename, "w");'
    if text.count(upload) != 1 or text.count(', upload_filename);') != 2:
        raise ValueError('unsupported firmware upload layout')
    text = text.replace(upload, 'const std::string upload_filename = line.substr(4);\n        upload_fp = v2_sd_fopen(upload_filename.c_str(), "w");')
    text = text.replace(', upload_filename);', ', upload_filename.c_str());')
    remove = 'remove(DEFAULT_OVERRIDE_FILE);'
    if text.count(remove) != 1:
        raise ValueError('unsupported firmware override deletion layout')
    text = text.replace(remove, 'v2_sd_remove(DEFAULT_OVERRIDE_FILE);')
    text = text.replace(old, '    int inst = static_cast<int>(reinterpret_cast<intptr_t>(param));')
    old_diagnostic = 'printf("WARNING: dropped bytes detected on USB Comms%d: %lu\\n", inst + 1, db);'
    if text.count(old_diagnostic) != 1:
        raise ValueError('unsupported firmware console diagnostic layout')
    text = text.replace(old_diagnostic, 'printf("WARNING: dropped bytes detected on USB Comms%d: %lu\\n", inst + 1, static_cast<unsigned long>(db));')
    start_consoles = ('bool start_consoles()\n{\n'
        '    if(!create_message_queue()) {\n'
        '        printf("ERROR: failed to create comms i/o queue\\n");\n'
        '        return false;\n    }\n'
        '    printf("INFO: physical USB and serial consoles are unavailable on the host\\n");\n'
        '    return true;\n}')
    text, count = re.subn(r'^bool start_consoles\(\)\n\{.*?^\}',
                          lambda _: start_consoles, text, flags=re.M | re.S)
    if count != 1:
        raise ValueError('unsupported firmware console startup layout')
    new_usb = '    usb_configuration = read_usb_configuration(cr);\n    printf("INFO: dfu is %s\\n", usb_configuration.dfu_enabled ? "enabled" : "disabled");'
    if new_usb in text:
        text = text.replace(new_usb, '    printf("WARNING: USB device and host functions are unsupported by the host simulator\\n");')
        usb_startup = r'^static void advance_usb_startup\(\)\n\{.*?^\}'
        text, count = re.subn(usb_startup, 'static void advance_usb_startup() {}', text, flags=re.M | re.S)
        if count != 1:
            raise ValueError('unsupported firmware USB startup layout')
    elif 'read_usb_configuration(' in text or 'advance_usb_startup(' in text:
        raise ValueError('unsupported firmware USB configuration layout')
    usb = ('        config_second_usb_serial = cr.get_bool(cm, "second_usb_serial_enable", false) ? 1 : 0;\n'
           '        printf("INFO: second usb serial is %s\\n", config_second_usb_serial ? "enabled" : "disabled");')
    if text.count(usb) != 1:
        raise ValueError('unsupported firmware USB configuration layout')
    text = text.replace(usb, '        if(cr.get_bool(cm, "second_usb_serial_enable", false))\n'
                             '            printf("WARNING: USB serial is unsupported by the host simulator\\n");')
    uart = '        bool enabled = cr.get_bool(ucm, "enable", false);'
    if text.count(uart) != 1:
        raise ValueError('unsupported firmware UART configuration layout')
    text = text.replace(uart, '        if(cr.get_bool(ucm, "enable", false))\n'
                              '            printf("WARNING: auxiliary UART is unsupported by the host simulator\\n");\n'
                              '        bool enabled = false;')
    normal_done = '                os->set_done(); // set after all possible output\n'
    if text.count(normal_done) != 1:
        raise ValueError('unsupported firmware command done layout')
    text = text.replace(normal_done, '')
    command_end = '            }\n\n        } else {\n            // timed out or other error'
    if text.count(command_end) != 1:
        raise ValueError('unsupported firmware command completion layout')
    text = text.replace(command_end, '            }\n            os->set_done();\n            os->release_work();\n\n'
                                     '        } else {\n            // timed out or other error')
    query_simple = '            if(!queries.full()) {\n                queries.push_back({os, nullptr});\n            }'
    if text.count(query_simple) != 1:
        raise ValueError('unsupported firmware instant query layout')
    text = text.replace(query_simple, '            taskENTER_CRITICAL();\n'
        '            if(!queries.full()) {\n                os->retain_work();\n'
        '                queries.push_back({os, nullptr});\n            }\n'
        '            taskEXIT_CRITICAL();')
    query_named = ('                } else if(!queries.full()) {\n'
                   '                    // Handle $I and $S as instant queries\n'
                   '                    queries.push_back({os, strdup(line)});\n'
                   '                }')
    if text.count(query_named) != 1:
        raise ValueError('unsupported firmware named query layout')
    text = text.replace(query_named, '                } else {\n'
        '                    char *query_line = strdup(line);\n'
        '                    taskENTER_CRITICAL();\n'
        '                    if(query_line != nullptr && !queries.full()) {\n'
        '                        os->retain_work();\n'
        '                        queries.push_back({os, query_line});\n'
        '                        query_line = nullptr;\n'
        '                    }\n                    taskEXIT_CRITICAL();\n'
        '                    free(query_line);\n                }')
    query_loop = '    while(!queries.empty()) {\n        struct query_t q = queries.pop_front();'
    if text.count(query_loop) != 1:
        raise ValueError('unsupported firmware query consumer layout')
    text = text.replace(query_loop, '    (void)need_done;\n    for(;;) {\n'
        '        taskENTER_CRITICAL();\n        if(queries.empty()) {\n'
        '            taskEXIT_CRITICAL();\n            break;\n        }\n'
        '        struct query_t q = queries.pop_front();\n        taskEXIT_CRITICAL();')
    query_done = ('        // on last one (Does presume they are the same os though)\n'
                  '        // FIXME may not work as expected when there are multiple I/O channels and output streams\n'
                  '        if(need_done && queries.empty()) q.query_os->set_done();')
    if text.count(query_done) != 1:
        raise ValueError('unsupported firmware query completion layout')
    text = text.replace(query_done, '        q.query_os->set_done();\n        q.query_os->release_work();')
    # G4 and other `safe_sleep` waits last simulated time: FreeRTOS ticks here are wall clock, and the paced
    # simulated clock may run slower than that, which cut dwells short (a spindle had not reached speed).
    sleep_loop = ('    while(ms > 0) {\n        vTaskDelay(delayms);\n')
    sleep_count = ('\n        if(ms > 10) {\n            ms -= 10;\n        } else {\n'
                   '            break;\n        }\n    }\n')
    if text.count(sleep_loop) != 1 or text.count(sleep_count) != 1:
        raise ValueError('unsupported firmware safe_sleep layout')
    text = text.replace(sleep_loop, '    const double wake_us = sim_v2_timer_now_us() + ms * 1000.0;\n'
                                    '    while(sim_v2_timer_now_us() < wake_us) {\n        vTaskDelay(delayms);\n')
    text = text.replace(sleep_count, '    }\n')
    text = text.replace('#include "v2_sd_stream.h"',
                        '#include "v2_sd_stream.h"\nextern "C" double sim_v2_timer_now_us();')
    digest = lambda data: hashlib.sha256(data).hexdigest()
    output.mkdir(parents=True)
    (output / 'Consoles.cpp').write_text(text)
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
