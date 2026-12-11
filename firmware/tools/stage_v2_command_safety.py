#!/usr/bin/env python3
"""Reject embedded-only shell commands in a staged, known V2 firmware source."""
import argparse
import hashlib
import json
from pathlib import Path
import re

SUPPORTED = {
    'b9504495c662f2dc73d8dd51ca92c972b281f7f3f1ac0d03d40c6b3a5d78a1de',
    '6c1b350a967d1917cc563019867ed38aa5ac439b19851ace6bfc7a1926f93eb0',
    '307796690f86d72f9c2d6fde49496296579e3be77019a4d5bd15d5060c1de4cb',
}
COMMANDS = ('break', 'reset', 'flash', 'dfu', 'qspi', 'msc')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent if source.name == 'src' and source.parent.name == 'Firmware' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside firmware source')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = (source / 'CommandShell.cpp').read_bytes()
    digest = lambda data: hashlib.sha256(data).hexdigest()
    if digest(raw) not in SUPPORTED:
        raise ValueError('unsupported firmware command shell')
    text = raw.decode()
    for name in COMMANDS:
        signature = f'bool CommandShell::{name}_cmd(std::string& params, OutputStream& os)'
        pattern = '^' + re.escape(signature) + r'\n\{.*?^\}'
        replacement = (signature + '\n{\n    (void)params;\n'
                       f'    os.printf("ERROR: {name} is unsupported by the host simulator\\n");\n'
                       '    return true;\n}')
        text, count = re.subn(pattern, lambda _: replacement, text, flags=re.M | re.S)
        if count != 1:
            raise ValueError(f'unsupported firmware command layout: {name}')
    embedded_usb = '#include "usb_device.h"\nextern "C" int config_msc_enable;\nextern Pin *msc_led;\n'
    if text.count(embedded_usb) != 1:
        raise ValueError('unsupported firmware USB command layout')
    text = text.replace(embedded_usb, '')
    stop_pattern = r'^static (?:void stop_everything\(void\)|bool stop_everything\(OutputStream& os(?:, const FIL\* reservation = nullptr)?\))\n\{.*?^\}'
    text, count = re.subn(stop_pattern, '', text, flags=re.M | re.S)
    if count != 1 or 'stop_everything(' in text:
        raise ValueError('unsupported firmware shutdown layout')
    if digest(raw) == '307796690f86d72f9c2d6fde49496296579e3be77019a4d5bd15d5060c1de4cb':
        pattern = r'^static bool prepare_idle_storage_shutdown\(OutputStream& os\)\n\{.*?^\}'
        text, count = re.subn(pattern, '', text, flags=re.M | re.S)
        if count != 1 or 'prepare_idle_storage_shutdown(' in text:
            raise ValueError('unsupported firmware USB shutdown helper layout')
        for header in ('UsbApplication.h', 'UsbHandoff.h', 'FlashImageReservation.h'):
            include = f'#include "usb/{header}"\n'
            if text.count(include) != 1:
                raise ValueError('unsupported firmware USB handoff includes')
            text = text.replace(include, '')
    pin_check = '''    char port = 0;
    uint16_t pin_no = 0;
    size_t pos;
    if(!Pin::parse_pin(gpio, port, pin_no, pos)) {
        os.printf("Illegal pin name: %s\\n", gpio.c_str());
        return true;
    }

    // FIXME need to handle allocated pins, but that would require a list of all allocated pins
    // Maybe if we add a -f flag we could deinit the pin first but that would leave the pin deallocated
    if(Pin::is_allocated(port, pin_no)) {'''
    host_pin_check = '''    if(Pin::external_pin_index(gpio) < 0) {
        os.printf("Illegal pin name: %s\\n", gpio.c_str());
        return true;
    }

    if(Pin::has_external_pin(gpio)) {'''
    if text.count(pin_check) != 1:
        raise ValueError('unsupported firmware GPIO command layout')
    text = text.replace(pin_check, host_pin_check)
    # The target toolchain exposes isnan globally; native C++ exposes std::isnan.
    text, count = re.subn(r'(?<![\w:])isnan\(', 'std::isnan(', text)
    if count != 5:
        raise ValueError('unsupported firmware floating-point checks')
    for old, new in (
        ('os.printf("FAIL - file size is bad: %d\\n", file_size);',
         'os.printf("FAIL - file size is bad: %s\\n", std::to_string(file_size).c_str());'),
        ('os.printf("READY - %d\\n", file_size);',
         'os.printf("READY - %s\\n", std::to_string(file_size).c_str());'),
        ('printf("DEBUG: fast download over USB serial ended: %d\\n", state);',
         'printf("DEBUG: fast download over USB serial ended: %zd\\n", state);'),
    ):
        if text.count(old) != 1:
            raise ValueError('unsupported firmware download diagnostic layout')
        text = text.replace(old, new)
    # The embedded FatFs DWORD is 32-bit while host unsigned long is 64-bit.
    # Match printf arguments and widen before converting sectors to bytes.
    for old, new in (
        ('(DWORD)finfo.fsize, finfo.fname', 'static_cast<unsigned long>(finfo.fsize), finfo.fname'),
        ('s1, p1, s2);', 'static_cast<unsigned long>(s1), static_cast<unsigned long>(p1), static_cast<unsigned long>(s2));'),
        ('p1 * fs->csize * 512);', 'static_cast<unsigned long>(p1) * fs->csize * 512);'),
    ):
        if text.count(old) != 1:
            raise ValueError('unsupported firmware directory listing layout')
        text = text.replace(old, new)
    # C stdio paths must resolve under the instance's virtual card.
    if text.count('fopen(') != 4 or text.count('#include "CommandShell.h"') != 1:
        raise ValueError('unsupported firmware command file-open layout')
    text = text.replace('#include "CommandShell.h"', '#include "CommandShell.h"\n#include "v2_sd_stdio.h"\n#include "v2_sd_stream.h"')
    for name, expected in (('fsin', 3), ('fsout', 2)):
        old = f'std::fstream {name};'
        if text.count(old) != expected:
            raise ValueError('unsupported firmware command stream layout')
        text = text.replace(old, f'V2SdFileStream {name};')
    text = text.replace('fopen(', 'v2_sd_fopen(')
    if text.count('remove(') != 3 or text.count('rename(') != 3:
        raise ValueError('unsupported firmware command file-mutation layout')
    text = text.replace('remove(', 'v2_sd_remove(').replace('rename(', 'v2_sd_rename(')
    output.mkdir(parents=True)
    (output / 'CommandShell.cpp').write_text(text)
    (output / 'inputs.json').write_text(json.dumps({'firmware': digest(raw),
        'stager': digest(Path(__file__).read_bytes())}, indent=2, sort_keys=True) + '\n')


if __name__ == '__main__':
    main()
