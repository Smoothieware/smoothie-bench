#!/usr/bin/env python3
"""Copy the Makera community firmware into a build stage and apply the host edits.

Usage: stage_makera.py FIRMWARE_SRC STAGE_DIR
Every patch must match exactly once, so a firmware update cannot silently drop one.
"""
import pathlib
import shutil
import sys

source, stage = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
here = pathlib.Path(__file__).resolve().parent.parent

EXCLUDED = [
    "testframework", "libs/SDFAT.cpp", "libs/SDFAT.h", "libs/USBDevice", "libs/ChaNFS", "libs/LPC17xx/LPC17xxLib", "libs/ADC/adc.cpp", "libs/heap/heap_5.c", "libs/heap/heap_api.cpp", "libs/heap/heap_debug.cpp",
    "modules/tools/canopen", "modules/tools/spindle/Modbus", "modules/tools/spindle/SoftSerial",
    "modules/tools/spindle/ModbusSpindleControl.cpp", "modules/tools/spindle/HuanyangSpindleControl.cpp",
    "modules/tools/spindle/VESCSpindleControl.cpp", "modules/tools/scaracal",
    "modules/tools/rotarydeltacalibration", "libs/MRI_Hooks.cpp", "modules/utils/wifi/M8266HostIf_LPC17xx.cpp",
    "modules/utils/wifi/WifiProvider.cpp",
]

PATCHES = [
    # Report every configured pin, so the bench can declare it.
    ("libs/Pin.cpp", '#include "port_api.h"\n', '#include "port_api.h"\nnamespace mk { void pin_configured(int, bool); }\n'),
    ("libs/Pin.cpp", "                return this;\n            }\n        }\n    }\n\n    // from_string failed",
     "                mk::pin_configured(this->port_number * 32 + this->pin, value.find('v') == std::string::npos);\n                return this;\n            }\n        }\n    }\n\n    // from_string failed"),
    # Cortex-M interrupt mask registers: the host runs handlers without preemption.
    ("modules/utils/mainbutton/MainButtonLed.cpp", '__asm volatile("mrs %0, primask" : "=r"(value));', "value = 0;"),
    ("modules/utils/mainbutton/MainButtonLed.cpp", '__asm volatile("mrs %0, basepri" : "=r"(value));', "value = 0;"),
    ("modules/utils/mainbutton/MainButtonLed.cpp", '__asm volatile("msr basepri, %0" : : "r"(value) : "memory");', "(void)value;"),
    # Waiting loops poll ON_IDLE without reading the clock: time must still pass.
    ("libs/Kernel.cpp", "void Kernel::call_event(_EVENT_ENUM id_event, void * argument)\n{\n",
     "void Kernel::call_event(_EVENT_ENUM id_event, void * argument)\n{\n    if (id_event == ON_IDLE) wait_us(10);\n"),
    ("libs/StepperMotor.h", "        int32_t steps_to_target(float);\n",
     "        int32_t steps_to_target(float);\n        const Pin& bench_step_pin() const { return step_pin; }\n"
     "        const Pin& bench_direction_pin() const { return dir_pin; }\n"),
    ("main.cpp", "int main()\n{", "int firmware_main()\n{"),
    # Z1 family: the ESP32 module that sends the factory settings is not emulated; the bench gives the model.
    ("libs/Kernel.cpp", "    const remote::Result factory_result = remote::receive_factory_settings(*this->serial, previous, received);",
     "    if (mk::factory_model()) received.MachineModel = static_cast<Machine>(mk::factory_model());\n"
     "    const remote::Result factory_result = remote::Result::success;"),
    ("libs/Kernel.cpp", "        remote::finish_factory_settings(*this->serial, stored);\n", ""),
    ("libs/Kernel.cpp", '#include "modules/communication/RemoteTransfer.h"\n',
     '#include "modules/communication/RemoteTransfer.h"\nnamespace mk { int factory_model(); }\n'),
]

stage.mkdir(parents=True, exist_ok=False)
src = stage / "src"
shutil.copytree(source, src)
for name in EXCLUDED:
    path = src / name
    if path.is_dir():
        shutil.rmtree(path)
    elif path.exists():
        path.unlink()
    else:
        sys.exit(f"stage_makera: excluded path is gone from the firmware: {name}")
shutil.copytree(here / "overlay", src, dirs_exist_ok=True)
for relative, old, new in PATCHES:
    path = src / relative
    text = path.read_text(errors="surrogateescape")
    if text.count(old) != 1:
        sys.exit(f"stage_makera: expected one match in {relative}, got {text.count(old)}: {old[:60]!r}")
    path.write_text(text.replace(old, new), errors="surrogateescape")
for folder in ("shim", "host"):
    shutil.copytree(here / folder, stage / folder)
shutil.copy(here / "Makefile.makera", stage / "Makefile.makera")
shutil.copy(here.parent / "host" / "bench_wire.h", stage / "host" / "bench_wire.h")
(stage / "recipe").mkdir()
shutil.copy(here / "recipe" / "build.sh", stage / "recipe" / "build.sh")
print(f"stage_makera: {len(PATCHES)} patches applied")
