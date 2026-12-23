#!/usr/bin/env python3
"""Add motion observation hooks to a staged SmoothieV2 source copy."""
import argparse
import re
from pathlib import Path
import sys

PATCHES = (
    ('modules/tools/endstops/Endstops.cpp', '#include "benchmark_timer.h"',
     '#include "benchmark_timer.h"\n#include "v2_bench_stream.h"\n\n'
     'namespace {\n'
     'void bench_homing_move(float* delta, float feed, std::size_t count, float debounce_ms, bool backing_off = false)\n'
     '{\n'
     '    unsigned axes = 0;\n'
     '    for (std::size_t axis = 0; axis < count && axis < 8; ++axis) {\n'
     '        if (delta[axis] != 0) axes |= 1U << axis;\n'
     '    }\n'
     '    smoothie::server::HomingCycle motion(feed, axes, backing_off, debounce_ms);\n'
     '    if (!motion.ready()) return;\n'
     '    Robot::getInstance()->delta_move(delta, feed, count);\n'
     '    Conveyor::getInstance()->wait_for_idle();\n'
     '}\n}\n'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(deltas, slow_rate, 3);',
     'bench_homing_move(deltas, slow_rate, 3, debounce_ms, true);'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, feed_rate, 3);',
     'bench_homing_move(delta, feed_rate, 3, debounce_ms);'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, homing_axis[X_AXIS].fast_rate, 3);',
     'bench_homing_move(delta, homing_axis[X_AXIS].fast_rate, 3, debounce_ms);'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, homing_axis[Y_AXIS].fast_rate, 3);',
     'bench_homing_move(delta, homing_axis[Y_AXIS].fast_rate, 3, debounce_ms);'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, homing_axis[Z_AXIS].fast_rate, 3);',
     'bench_homing_move(delta, homing_axis[Z_AXIS].fast_rate, 3, debounce_ms);'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, homing_axis[i].fast_rate, i + 1);',
     'bench_homing_move(delta, homing_axis[i].fast_rate, i + 1, debounce_ms);'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, feed_rate, homing_axis.size());\n    // wait until finished\n'
     '    Conveyor::getInstance()->wait_for_idle();\n\n    // Start moving the axes towards the endstops slowly',
     'bench_homing_move(delta, feed_rate, homing_axis.size(), debounce_ms, true);\n\n'
     '    // Start moving the axes towards the endstops slowly'),
    ('modules/tools/endstops/Endstops.cpp',
     'Robot::getInstance()->delta_move(delta, feed_rate, homing_axis.size());\n    // wait until finished\n'
     '    Conveyor::getInstance()->wait_for_idle();\n\n    // we did not complete movement',
     'bench_homing_move(delta, feed_rate, homing_axis.size(), debounce_ms);\n\n    // we did not complete movement'),
    ('robot/Conveyor.h', '#include "Module.h"', '#include "Module.h"\n#include "v2_conveyor_flags.h"'),
    ('robot/Conveyor.h',
     '    struct {\n        volatile bool running:1;\n        volatile bool allow_fetch:1;\n        volatile bool hold_queue:1;\n        volatile uint8_t continuous_mode:2;\n        bool flush:1;\n        bool halted:1;\n    };',
     '    union {\n        uint8_t sim_conveyor_flags;\n        SimV2ConveyorFlag<0, 1> running;\n        SimV2ConveyorFlag<1, 1> allow_fetch;\n        SimV2ConveyorFlag<2, 1> hold_queue;\n        SimV2ConveyorFlag<3, 2> continuous_mode;\n        SimV2ConveyorFlag<5, 1> flush;\n        SimV2ConveyorFlag<6, 1> halted;\n    };'),
    ('modules/tools/zprobe/ZProbe.cpp', '#include "ZProbe.h"',
     '#include "ZProbe.h"\n#include "v2_bench_stream.h"'),
    ('modules/tools/zprobe/ZProbe.cpp',
     '    // move Z down\n    bool dir = (!reverse_z != reverse);',
     '    smoothie::server::ProbeCycle bench_probe(Pin::external_pin_index(pin.to_string()), feedrate);\n'
     '    if (!bench_probe.ready()) { probing = false; return false; }\n\n'
     '    // move Z down\n    bool dir = (!reverse_z != reverse);'),
    ('modules/tools/zprobe/ZProbe.cpp',
     '    Conveyor::getInstance()->wait_for_idle();\n    if(Module::is_halted()) return false;',
     '    Conveyor::getInstance()->wait_for_idle();\n    if(Module::is_halted()) { probing = false; return false; }'),
    ('modules/tools/zprobe/ZProbe.cpp',
     "    float rate = (gcode.has_arg('F')) ? gcode.get_arg('F') / 60 : this->slow_feedrate;\n"
     "    // we can't have segmentation on when probing",
     "    float rate = (gcode.has_arg('F')) ? gcode.get_arg('F') / 60 : this->slow_feedrate;\n"
     '    smoothie::server::ProbeCycle bench_probe(Pin::external_pin_index(pin.to_string()), rate);\n'
     '    if (!bench_probe.ready()) { probing = false; return; }\n'
     "    // we can't have segmentation on when probing"),
    ('modules/tools/zprobe/ZProbe.cpp', '            printf("ERROR: config-zprobe: Unknown leveling stratagy: %s", leveling.c_str());',
     '            printf("ERROR: config-zprobe: Unknown leveling stratagy: %s", leveling.c_str());\n            return false;'),
    ('modules/tools/zprobe/ZProbe.cpp', '                printf("ERROR: config-zprobe: failed to load %s leveling strategy\\n", leveling.c_str());',
     '                printf("ERROR: config-zprobe: failed to load %s leveling strategy\\n", leveling.c_str());\n                return false;'),
    ('modules/tools/zprobe/ZProbe.cpp', '            printf("ERROR: config-zprobe: Unknown calibration stratagy: %s", calibration.c_str());',
     '            printf("ERROR: config-zprobe: Unknown calibration stratagy: %s", calibration.c_str());\n            return false;'),
    ('modules/tools/zprobe/ZProbe.cpp', '                printf("ERROR: config-zprobe: failed to load %s calibration strategy\\n", calibration.c_str());',
     '                printf("ERROR: config-zprobe: failed to load %s calibration strategy\\n", calibration.c_str());\n                return false;'),
    ('modules/tools/zprobe/ZProbe.cpp', '                if(leveling_strategy->handle_gcode(gcode, os)) {\n                    return true;\n\n                } else if(calibration_strategy->handle_gcode(gcode, os)) {',
     '                if(leveling_strategy && leveling_strategy->handle_gcode(gcode, os)) {\n                    return true;\n\n                } else if(calibration_strategy && calibration_strategy->handle_gcode(gcode, os)) {'),
    ('modules/tools/zprobe/ZProbe.cpp', '                if(i == 0) {\n                    if(leveling_strategy->handle_gcode(gcode, os)) {',
     '                if(i == 0) {\n                    if(leveling_strategy && leveling_strategy->handle_gcode(gcode, os)) {'),
    ('modules/tools/zprobe/ZProbe.cpp', '                } else if(i == 1) {\n                    if(calibration_strategy->handle_gcode(gcode, os)) {',
     '                } else if(i == 1) {\n                    if(calibration_strategy && calibration_strategy->handle_gcode(gcode, os)) {'),
    ('modules/utils/display/st7920/ST7920.cpp', '        uint32_t t = get_microseconds();\n        uint32_t st= t + us;\n        // allow for wrap\n        if(st >= t) {\n            while(st > get_microseconds()) ;\n        } else {\n            while(st < get_microseconds()) ;\n        }',
     '        extern double sim_v2_st7920_advance(unsigned);\n        sim_v2_st7920_advance(us);'),
    ('Module.cpp', '#include "Module.h"', '#include "Module.h"\n#include "sim_v2_hooks.h"'),
    ('Module.cpp', '                j.second->on_halt(flg);',
     '                SimV2ModuleScope sim_scope(j.second, "on_halt");\n                j.second->on_halt(flg);'),
    ('Module.cpp', '            x.module->on_halt(flg);',
     '            SimV2ModuleScope sim_scope(x.module, "on_halt");\n            x.module->on_halt(flg);'),
    ('Module.cpp', '                    j.second->in_command_ctx(idle);',
     '                    SimV2ModuleScope sim_scope(j.second, "in_command_ctx");\n                    j.second->in_command_ctx(idle);'),
    ('Module.cpp', '                x.module->in_command_ctx(idle);',
     '                SimV2ModuleScope sim_scope(x.module, "in_command_ctx");\n                x.module->in_command_ctx(idle);'),
    ('modules/utils/display/tm1638/TM1638.cpp', 'extern "C" uint32_t get_microseconds();\nstatic void delayMicroseconds(uint32_t us)\n{\n    uint32_t t = get_microseconds();\n    uint32_t st= t + us;\n    // allow for wrap\n    if(st >= t) {\n        while(st > get_microseconds()) ;\n    } else {\n        while(st < get_microseconds()) ;\n    }\n}',
     'extern "C" double sim_v2_timer_now_us();\nextern "C" void sim_v2_timer_advance_to(double);\nstatic void delayMicroseconds(uint32_t us)\n{\n    sim_v2_timer_advance_to(sim_v2_timer_now_us() + us);\n}'),
    ('libs/OutputStream.h', 'OutputStream() : xWriteMutex(nullptr), os(nullptr), fdbuf(nullptr), deleteos(false) { usb_flag= closed= uploading= false; clear_flags(); };',
     'OutputStream() : xWriteMutex(nullptr), os(nullptr), fdbuf(nullptr), deleteos(false) { usb_flag= closed= uploading= stop_request= false; clear_flags(); };'),
    ('libs/OutputStream.h', 'OutputStream(std::ostream *o) : xWriteMutex(nullptr), os(o), fdbuf(nullptr), deleteos(false) { usb_flag= closed= uploading= false; clear_flags(); };',
     'OutputStream(std::ostream *o) : xWriteMutex(nullptr), os(o), fdbuf(nullptr), deleteos(false) { usb_flag= closed= uploading= stop_request= false; clear_flags(); };'),
    ('modules/utils/dro/dro.h', '        uint32_t poll_freq;', '        uint32_t poll_freq{10};'),
    ('modules/tools/lathe/Lathe.cpp', 'with debounce %lu us, and minimum width %lu', 'with debounce %u us, and minimum width %u'),
    ('modules/tools/lathe/Lathe.cpp', '#include "Lathe.h"', '#include "Lathe.h"\nextern uint32_t bench_index_us();'),
    ('modules/tools/lathe/Lathe.cpp', 'uint32_t n = get_microseconds();', 'uint32_t n = bench_index_us();'),
    ('modules/tools/lathe/Lathe.cpp', '                    while(curindex == index_pulse.load()) {',
     '                    while(curindex == index_pulse.load()) {\n                        safe_sleep(1);'),
    ('modules/tools/lathe/Lathe.cpp', '                        while(curindex+2 > index_pulse.load()) {',
     '                        while(curindex+2 > index_pulse.load()) {\n                            safe_sleep(1);'),
    ('modules/utils/player/Player.cpp', '#include "Player.h"', '#include "Player.h"\n#include "v2_player_files.h"\n#include "v2_task.h"'),
    ('modules/utils/player/Player.cpp', '                    abort_command(cmd, nullos);\n\n                    if(!currentfn.empty()) {',
     '                    abort_command(cmd, nullos);\n                    if (!sim_v2_join_aborted_player()) { gcode.set_error("player task did not stop"); return true; }\n\n                    if(!currentfn.empty()) {'),
    ('modules/utils/player/Player.cpp', 'fopen( this->filename.c_str(), "r")', 'sim_v2_player_fopen(this->filename.c_str(), "r")'),
    ('modules/utils/player/Player.cpp', 'stat(filename.c_str(), &buf)', 'sim_v2_player_stat(filename.c_str(), &buf)'),
    ('Dispatcher.cpp', '#include "Dispatcher.h"', '#include "Dispatcher.h"\n#include "sim_v2_hooks.h"'),
    ('Dispatcher.cpp', '\tfor (auto it = f.first; it != f.second; ++it) {\n\t\tif(it->second(gc, os)) {',
     '\tfor (auto it = f.first; it != f.second; ++it) {\n\t\tSimV2CommandScope sim_command_scope(gc.has_g() ? \'G\' : \'M\', gc.get_code(), it->second.target_type());\n\t\tif(it->second(gc, os)) {'),
    ('Dispatcher.cpp', '\tfor (auto it = f.first; it != f.second; ++it) {\n\t\tif(it->second(params, os)) {',
     '\tfor (auto it = f.first; it != f.second; ++it) {\n\t\tSimV2CommandScope sim_command_scope(cmd, it->second.target_type());\n\t\tif(it->second(params, os)) {'),
    ('robot/Planner.cpp', '#include "Planner.h"', '#include "Planner.h"\n#include "sim_v2_hooks.h"'),
    ('robot/Planner.cpp', '    return true;\n}\n\nvoid Planner::recalculate()',
     '    sim_v2_block_queued();\n    return true;\n}\n\nvoid Planner::recalculate()'),
    ('robot/Planner.cpp', '    block->locked= true;\n\n    // is_ticking was tested',
     '    sim_v2_race_checkpoint(block);\n    block->locked= true;\n    sim_v2_race_checkpoint(block);\n\n    // is_ticking was tested'),
    ('robot/Planner.cpp', '    block->maximum_rate = std::min(maximum_possible_rate, block->nominal_rate);',
     '    sim_v2_race_unprotected_write(block);\n    block->maximum_rate = std::min(maximum_possible_rate, block->nominal_rate);'),
    ('robot/Planner.cpp', '    block->accelerate_until = acceleration_ticks;',
     '    sim_v2_race_protected_write(block);\n    block->accelerate_until = acceleration_ticks;'),
    ('robot/Robot.cpp', 'cr.get_string(mm, driver_type_key, a >= 4 ? "external" : def_driver)',
     'cr.get_string(mm, driver_type_key, "external")'),
    ('robot/StepTicker.cpp', '#include "StepTicker.h"', '#include "StepTicker.h"\n#include "sim_v2_hooks.h"'),
    ('robot/StepTicker.cpp', '    StepTicker::getInstance()->step_tick();',
     '    sim_v2_step_tick_begin();\n    StepTicker::getInstance()->step_tick();\n    sim_v2_step_tick_end();'),
    ('robot/StepTicker.cpp', '    current_tick = 0;\n\n    if(ok) {',
     '    current_tick = 0;\n    if(ok) sim_v2_block_started(current_block);\n\n    if(ok) {'),
    ('robot/StepperMotor.h', '#include "Pin.h"', '#include "Pin.h"\n#include "sim_v2_hooks.h"'),
    ('robot/StepperMotor.h', '        uint8_t get_motor_id() const { return motor_id; }',
     '        uint8_t get_motor_id() const { return motor_id; }\n'
     '        const Pin& bench_step_pin() const { return step_pin; }\n'
     '        const Pin& bench_direction_pin() const { return dir_pin; }'),
    ('robot/StepperMotor.h', '            step_pin.set(1); step_count += (direction?-1:1);',
     '            step_pin.set(1); sim_v2_step_pulse(this, direction, dir_pin.physical_level()); step_count += (direction?-1:1);'),
    # The firmware only assigns detector_pin in the non-bulge branch.
    ('modules/tools/filamentdetector/FilamentDetector.cpp',
     '    filament_out_alarm= false;\n    bulge_detected= false;',
     '    detector_pin= nullptr;\n    filament_out_alarm= false;\n    bulge_detected= false;'),
    # `snprintf` is given the whole buffer at every offset: harmless on the board, but the host build's
    # _FORTIFY_SOURCE check aborts the firmware on the first `md5sum`.
    ('libs/md5.cpp', 'snprintf(buf + i * 2, sizeof(buf), "%02x", digest[i]);',
     'snprintf(buf + i * 2, sizeof(buf) - i * 2, "%02x", digest[i]);'),
)


def patch(root: Path) -> None:
    files = {}
    for relative, before, after in PATCHES:
        path = root / relative
        if path not in files:
            files[path] = path.read_text()
        count = files[path].count(before)
        if count != 1:
            raise ValueError(f'{relative}: expected one hook site, found {count}')
        files[path] = files[path].replace(before, after, 1)
    timer_bind = re.compile(r'std::bind\(\s*&([A-Za-z_]\w*::[A-Za-z_]\w*)\s*,\s*this\s*\)')
    timer_static = re.compile(r'(?<=, )([A-Za-z_]\w*::[A-Za-z_]\w*)(?=\))')
    handler_bind = re.compile(r'std::bind\(\s*&([A-Za-z_]\w*::[A-Za-z_]\w*)\s*,\s*this\s*,\s*_1\s*,\s*_2\s*\)')
    static_handler_bind = re.compile(r'std::bind\(\s*([A-Za-z_]\w*::[A-Za-z_]\w*)\s*,\s*_1\s*,\s*_2\s*\)')
    sources = list(root.rglob('*.cpp'))
    static_names = set()
    for path in sources:
        for line in files.get(path, path.read_text()).splitlines():
            if 'add_handler' in line and not line.lstrip().startswith('//'):
                static_names.update(static_handler_bind.findall(line.split('//', 1)[0]))
    # Static callbacks may be registered in a different source file.
    static_names = {name for name in static_names if any(
        re.search(r'\b' + re.escape(name) + r'\s*\([^;{}]*\)\s*(?:const\s*)?\{', files.get(path, path.read_text()))
        for path in sources)}
    for path in sources:
        content = files.get(path, path.read_text())
        lines = content.splitlines(keepends=True)
        timer_changed = False
        handler_names = set(static_names)
        for n, line in enumerate(lines):
            if line.lstrip().startswith('//'):
                continue
            updated = line
            if re.search(r'(SlowTicker|FastTicker)::getInstance\(\)->attach', line):
                def wrap_timer(match):
                    return 'sim_v2_named_timer("' + match.group(1) + '", ' + match.group(0) + ')'
                updated = timer_bind.sub(wrap_timer, line)
                if updated == line:
                    updated = timer_static.sub(wrap_timer, line)
                timer_changed |= updated != line
            if 'add_handler' in line:
                handler_names.update(match.group(1) for match in handler_bind.finditer(line.split('//', 1)[0]))
            lines[n] = updated
        content = ''.join(lines)
        handler_changed = False
        instrumented = set()
        for name in sorted(handler_names):
            definition = re.compile(r'\b' + re.escape(name) + r'\s*\([^;{}]*\)\s*(?:const\s*)?\{')
            def instrument(match):
                return match.group(0) + '\n    SimV2HandlerMethodScope sim_handler_scope("' + name + '");'
            content, count = definition.subn(instrument, content)
            handler_changed |= count > 0
            if count:
                instrumented.add(name)
        if instrumented or static_names:
            lines = content.splitlines(keepends=True)
            for n, line in enumerate(lines):
                if line.lstrip().startswith('//') or 'add_handler' not in line:
                    continue
                matches = [match.group(1) for match in handler_bind.finditer(line) if match.group(1) in instrumented]
                matches += [match.group(1) for match in static_handler_bind.finditer(line) if match.group(1) in static_names]
                stripped = line.strip()
                if len(matches) != 1 or not stripped.endswith(';') or not (stripped.startswith('THEDISPATCHER->add_handler(') or stripped.startswith('Dispatcher::getInstance()->add_handler(')):
                    continue
                indent = line[:len(line) - len(line.lstrip())]
                lines[n] = indent + '{ { SimV2FirmwareAllocationScope sim_alloc_scope; ' + stripped + ' } sim_v2_handler_method_register("' + matches[0] + '"); }\n'
                handler_changed = True
            content = ''.join(lines)
        if timer_changed or handler_changed:
            includes = ('#include "sim_v2_timer_hooks.h"\n' if timer_changed else '')
            includes += ('#include "sim_v2_hooks.h"\n' if handler_changed and '#include "sim_v2_hooks.h"' not in content else '')
            files[path] = includes + content
    for path, content in files.items():
        path.write_text(content)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path, help='staged Firmware/src directory')
    args = parser.parse_args()
    try:
        patch(args.source)
    except (OSError, ValueError) as exc:
        print(f'SmoothieV2 instrumentation failed: {exc}', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
