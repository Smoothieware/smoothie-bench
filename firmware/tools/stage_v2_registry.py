#!/usr/bin/env python3
"""Stage native V2 startup adaptations without modifying firmware inputs."""
import argparse
import hashlib
import json
from pathlib import Path
import re

OLD_MACRO = '#define REGISTER_MODULE(n, m) __attribute__ ((used,section(".registered_modules"))) static uint32_t RM_##n= (uint32_t)m;'
NEW_MACRO = '#define REGISTER_MODULE(n, m) __attribute__ ((used,section("registered_modules"))) static bool (*const RM_##n)(ConfigReader &)= m;'
OLD_LOOP = '''        extern uint32_t __registered_modules_start;
        extern uint32_t __registered_modules_end;
        uint32_t *g_pfnModules = &__registered_modules_start;
        while (g_pfnModules < &__registered_modules_end) {
            uint32_t *addr = g_pfnModules++;
            bool (*pfnModule)(ConfigReader & cr) = (bool (*)(ConfigReader & cr)) * addr;
            // this calls the registered create function for the module
            pfnModule(cr);
        }'''
INCLUDE = '#include "Module.h"'


def replace_once(text, old, new):
    if text.count(old) != 1:
        raise ValueError('unsupported firmware registry layout')
    return text.replace(old, new)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    source, output = args.source.resolve(), args.output.resolve()
    protected = source.parent if source.name == 'src' and source.parent.name == 'Firmware' else source
    if output == protected or protected in output.parents:
        raise ValueError('output must be outside the firmware source tree')
    if output.exists():
        raise FileExistsError(f'output already exists: {output}')
    raw = {name: (source / name).read_bytes() for name in ('Module.h', 'main.cpp')}
    module = replace_once(raw['Module.h'].decode(), OLD_MACRO, NEW_MACRO)
    main_cpp = replace_once(raw['main.cpp'].decode(), INCLUDE, INCLUDE + '\n#include "v2_module_registry.h"')
    main_cpp = replace_once(main_cpp, INCLUDE, INCLUDE + '\n#include "v2_module_support.h"')
    main_cpp = replace_once(main_cpp, INCLUDE, INCLUDE + '\n#include "v2_host_startup.h"')
    main_cpp = replace_once(main_cpp, INCLUDE, INCLUDE + '\n#include "v2_host_timer_driver.h"')
    main_cpp = replace_once(main_cpp, INCLUDE, INCLUDE + '\n#include "v2_thermal_startup.h"\n#include "v2_simulation_ini.h"\n#include "v2_bench_stream.h"')
    main_cpp = replace_once(main_cpp, INCLUDE, INCLUDE + '\n#include "sd_open.h"\n#include <ext/stdio_filebuf.h>\n#include <unistd.h>')
    main_cpp = replace_once(main_cpp, INCLUDE, INCLUDE + '\n#include <atomic>\n#include <time.h>')
    main_cpp = replace_once(main_cpp, '    extern bool config_error_detected;',
                            '    extern std::atomic<bool> config_error_detected;')
    main_cpp = replace_once(main_cpp, OLD_LOOP, '        smoothie::server::v2_load_registered_modules(cr);')
    main_cpp = replace_once(main_cpp, 'Adc::allocated_channels.size() > 0', 'Adc::allocated_count() > 0')
    # The host port's idle task would otherwise spin on a CPU core; the idle hook (enabled in FreeRTOSConfig.base.h) sleeps a moment instead.
    main_cpp = replace_once(main_cpp, 'extern "C" void vApplicationIdleHook( void )\n{',
                            'extern "C" void vApplicationIdleHook( void )\n{\n    { struct timespec idle_nap = {0, 500000}; nanosleep(&idle_nap, nullptr); }')
    main_cpp = replace_once(main_cpp, 'int main(int argc, char *argv[])\n{',
                            'int main(int argc, char *argv[])\n{\n    if (const int startup_error = v2_host_startup_prepare(argc, argv)) {\n        printf("ERROR: host startup failed: %d\\n", startup_error);\n        return 1;\n    }')
    main_cpp = replace_once(main_cpp, 'static void smoothie_startup(void *)\n{',
        'static void smoothie_startup(void *)\n{\n'
        '    if (!v2_host_start_timer_driver()) {\n'
        '        printf("ERROR: synthetic timer task could not start\\n");\n'
        '        abort();\n    }')
    main_cpp = replace_once(main_cpp,
        '        std::fstream fs;\n        fs.open("/sd/config.ini", std::fstream::in);\n        if(!fs.is_open()) {',
        '        auto config = smoothie::server::open_sd_file(v2_host_sd_root(), "/sd/config.ini", smoothie::server::SdOpenMode::Read);\n'
        '        if(config.fd < 0) {')
    main_cpp = replace_once(main_cpp, '        ConfigReader cr(fs);',
        '        __gnu_cxx::stdio_filebuf<char> config_buffer(config.fd, std::ios::in);\n'
        '        if(!config_buffer.is_open()) { close(config.fd); break; }\n'
        '        std::istream fs(&config_buffer);\n        ConfigReader cr(fs);\n'
        '        const auto unsupported_modules = smoothie::server::unsupported_native_modules(cr);\n'
        '        for (const auto& name : unsupported_modules)\n'
        '            printf("ERROR: unsupported native firmware module: %s\\n", name.c_str());\n'
        '        if (!unsupported_modules.empty()) break;')
    main_cpp = replace_once(main_cpp, '        fs.close();',
                            '        if (!smoothie::server::v2_configure_thermal_feedback(cr)) break;\n'
                            '        if (!smoothie::server::v2_configure_simulation_ini(cr)) break;\n'
                            '        config_buffer.close();')
    # The initial stream declaration must describe the calibrated motors.
    main_cpp = replace_once(main_cpp,
        '    if(ok) {\n        // led 1 off indicates boot complete',
        '    if (!smoothie::server::v2_configure_bench()) {\n'
        '        fflush(stdout);\n'
        '        _exit(78);\n'
        '    }\n\n'
        '    if(ok) {\n        // led 1 off indicates boot complete')
    # Embedded recovery consoles assume configured peripherals. A failed native
    # board must exit before network commands can reach uninitialized modules.
    main_cpp = replace_once(main_cpp, '        printf("ERROR: Configure failed\\n");',
        '        printf("ERROR: Configure failed\\n");\n'
        '        fflush(stdout);\n        _exit(78);')
    # Native timer and runtime setup is owned by the host, not STM32 HAL.
    main_cpp = replace_once(main_cpp, '    microsecond_init();',
                            '    // The host timer adapter is already initialized.')
    main_cpp = replace_once(main_cpp, '    main_system_setup();',
                            '    // Native process startup replaces STM32 clock and cache setup.')
    main_cpp = replace_once(main_cpp, '    benchmark_timer_init();',
                            '    // The host benchmark timer uses the simulator clock.')
    main_cpp = replace_once(main_cpp, '    if(setup_uart() < 0) {\n        printf("FATAL: UART setup failed\\n");\n    }',
                            '    // Physical serial consoles are unavailable on the host.')
    flash_pattern = r'^bool check_flashme_file\(OutputStream& os, bool errors\)\n\{.*?^\}'
    flash_replacement = ('bool check_flashme_file(OutputStream& os, bool errors)\n{\n'
                         '    if(errors) os.printf("ERROR: firmware flashing is unsupported by the host simulator\\n");\n'
                         '    return false;\n}')
    main_cpp, count = re.subn(flash_pattern, lambda _: flash_replacement, main_cpp, flags=re.M | re.S)
    if count != 1:
        raise ValueError('unsupported firmware flash-check layout')
    main_cpp = replace_once(main_cpp, '    bool flash_on_boot = true;', '    bool flash_on_boot = false;')
    main_cpp = replace_once(main_cpp,
        '                flash_on_boot = cr.get_bool(sm, "flash_on_boot", true);\n'
        '                printf("INFO: flash on boot is %s\\n", flash_on_boot ? "enabled" : "disabled");',
        '                if(cr.get_bool(sm, "flash_on_boot", false))\n'
        '                    printf("WARNING: flash on boot is unsupported by the host simulator\\n");')
    legacy_dfu = ('                config_dfu_required = enable_dfu ? 1 : 0; // set it in the USB stack\n'
                  '                printf("INFO: dfu is %s\\n", enable_dfu ? "enabled" : "disabled");')
    if legacy_dfu in main_cpp:
        main_cpp = replace_once(main_cpp, legacy_dfu,
            '                if(enable_dfu) printf("WARNING: DFU is unsupported by the host simulator\\n");\n'
            '                config_dfu_required = 0;')
    elif (hashlib.sha256(raw['main.cpp']).hexdigest() not in {
          '5594b634552a58422b41ca2b9ae1cc7d1ab1f48ed7a659d43efa59ed93bc4502',
          'd1fb8018da19e73f883647a2346e79ff99168e0ed141b938e6ba2aa8a8a104a1',
          } or 'config_dfu_required' in main_cpp or 'enable_dfu' in main_cpp):
        raise ValueError('unsupported firmware DFU configuration layout')
    main_cpp = replace_once(main_cpp,
        '                config_msc_enable = cr.get_bool(sm, "msc_enable", true) ? 1 : 0;\n'
        '                printf("INFO: MSC is %s\\n", config_msc_enable ? "enabled" : "disabled");',
        '                if(cr.get_bool(sm, "msc_enable", false))\n'
        '                    printf("WARNING: USB mass storage is unsupported by the host simulator\\n");\n'
        '                config_msc_enable = 0;')
    unsafe_printf = 'printf(config_error_msg.c_str());'
    if main_cpp.count(unsafe_printf) != 2:
        raise ValueError('unsupported firmware startup error reporting layout')
    main_cpp = main_cpp.replace(unsafe_printf, 'printf("%s", config_error_msg.c_str());')
    # The embedded target uses 32-bit long; native x86-64 Linux does not.
    format_changes = (
        ('PWM1 frequency set to %lu Hz', 'PWM1 frequency set to %u Hz'),
        ('PWM2 frequency set to %lu Hz', 'PWM2 frequency set to %u Hz'),
        ('illegal or inuse ADC3 channel: %lu', 'illegal or inuse ADC3 channel: %d'),
        ('ADC3 channel: %lu, scale:', 'ADC3 channel: %d, scale:'),
        ('channel: ADC3_%lu, scale:', 'channel: ADC3_%d, scale:'),
        ('monitor, channel: %lu', 'monitor, channel: %d'),
        ('free sbrk memory= %d, Total free= %d', 'free sbrk memory= %zu, Total free= %zu'),
        ('MCU clock rate= %lu Hz', 'MCU clock rate= %u Hz (0 means unavailable on host)'),
        ('vAssertCalled( %s, %ld )', 'vAssertCalled( %s, %u )'),
    )
    for old, new in format_changes:
        main_cpp = replace_once(main_cpp, old, new)
    # Firmware fault hooks stop at an ARM breakpoint; terminate the host
    # process instead so a failed board cannot continue as if it were sound.
    breakpoint = '__asm("bkpt #0");'
    if main_cpp.count(breakpoint) != 4:
        raise ValueError('unsupported firmware fault-hook layout')
    main_cpp = main_cpp.replace(breakpoint, 'abort();')
    main_cpp = replace_once(main_cpp, '__asm volatile ("bkpt #0");', 'abort();')
    project = Path(__file__).resolve().parents[1]
    shared = project
    digest = lambda data: hashlib.sha256(data).hexdigest()
    manifest = {
        'firmware': {name: digest(data) for name, data in raw.items()},
        'stager': digest(Path(__file__).read_bytes()),
        'registry_adapter': digest((shared / 'host/v2_module_registry.cpp').read_bytes()),
        'registry_header': digest((shared / 'host/v2_module_registry.h').read_bytes()),
        'module_support_adapter': digest((shared / 'host/v2_module_support.cpp').read_bytes()),
        'module_support_header': digest((shared / 'host/v2_module_support.h').read_bytes()),
        'startup_adapter': digest((shared / 'host/v2_host_startup.cpp').read_bytes()),
        'startup_header': digest((shared / 'host/v2_host_startup.h').read_bytes()),
        'mac_parser': digest((project / 'host/network/mac_address.h').read_bytes()),
        'sd_open_adapter': digest((project / 'host/storage/sd_open.cpp').read_bytes()),
        'sd_open_header': digest((project / 'host/storage/sd_open.h').read_bytes()),
    }
    output.mkdir(parents=True)
    (output / 'Module.h').write_text(module)
    (output / 'main.cpp').write_text(main_cpp)
    (output / 'inputs.json').write_text(json.dumps(manifest, sort_keys=True, indent=2) + '\n')


if __name__ == '__main__':
    main()
