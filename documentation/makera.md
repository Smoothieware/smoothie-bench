# Makera machines

smoothie-bench simulates the Makera desktop CNC machines with their real firmware. The bench uses community
release 2.3.1c of Carvera Community Firmware, a Smoothieware V1 fork for the LPC1768. smoothie-bench compiles it for
x86-64 with a virtual chip (`firmware/makera`) and runs it as one process per board, like the SmoothieV2 firmware.
Makera boards always run this firmware: the fast board only imitates SmoothieV2 and is never used for them.

## Machines in the shop

| Shop machine | Firmware | Notes |
| --- | --- | --- |
| Makera Carvera | Carvera family, model 1 | 200 W spindle, six-tool changer, wireless probe, tool setter, laser, rotary A axis |
| Makera Carvera Air | Carvera family, model 2 | 200 W spindle, manual quick tool change, probe, tool setter, laser, rotary A axis |
| Makera Z1 | Z1 family, model 3 | open-loop motors, 150 W spindle, manual tool change, probe, laser, rotary A axis |
| Makera Z1 Pro | Z1 family, model 4 | closed-loop motors, otherwise like the Z1 |
| Makera A1S, Makera A1S ATC | stand-ins | The pinned firmware has no A1S model. These run the Carvera Air and Carvera profiles with the A1S size and a 600 W spindle. They are marked as stand-ins in their names. |

The four firmware profiles use motor settings and pin assignments from the corresponding default files
(`config.default`, `config2.default`, `config_z1.default`, `config_z1pro.default`). The visible models are simple
primitive-shape approximations, not scans of the real machines. All values are synthetic and do not prove how a real
machine behaves.

## What is simulated

- Boot, homing (`$H`, and the home-on-boot the firmware does), the model number in the status line.
- Automatic tool change on the Carvera: `M6 T<n>` drops and picks tools from the rack, with the drawbar clamp motor,
  rack position sensor and tool length measurement on the tool setter. Tool slots come from `custom_tool_slots.txt`
  on the card, written from the rack in the machine definition.
- Manual tool change on the Air, Z1 and Z1 Pro: the firmware asks for the tool and waits for the front button. Press the
  button input of the machine in the bench (the `main_button` input) to continue.
- Wireless probe and tool setter: `G38.2` and the calibration macros touch the simulated workpiece and setter.
- Spindle on `M3 S<rpm>`, with the speed read back by the firmware (`M957`) from a synthetic tachometer.
- Laser module: `M321` enters laser mode, `M3` arms it, a `G1` move with `S` fires it, `M322` leaves laser mode.
- Rotary A axis, vacuum, light and other relays, front button, emergency stop and the safety inputs at rest.
- The Makera framed console protocol and the HTTP and WebSocket services reach the board through its redirected ports.

## Controls and connections

Use the board's redirected ports. An HTTP request to `/` returns the firmware version. On the WebSocket
path `/command`, send one line per text message, or send a realtime character such as `?` by itself.
The adapter accepts masked, unfragmented text messages up to 4096 bytes. Native clients can also send
Makera packets on either port. All connected consoles share the board's replies. The browser bridge
forwards status, diagnostics and console text. It has no upload service.

For a manual tool change, send `M6 T2`, wait for the status to change to `<Tool|…>` and press and release `main_button`.
Use the following electrical levels when driving the inputs directly. A pair gives the level at rest
followed by the level when pressed. The A1S profiles use their borrowed controller's wiring.

| Controller | Front button | Emergency stop | Closed cover |
| --- | --- | --- | --- |
| Carvera | P1.16 (0 → 1) | P0.26 (1 → 0) | P1.9 high |
| Carvera Air | P2.13 (1 → 0) | P0.20 (0 → 1) | P1.8 low |
| Z1 and Z1 Pro | P1.8 (1 → 0) | P0.20 (0 → 1) | P1.9 and P1.14 both low |

The bench input API uses sixteen-pin banks. The front button is PD0 on Carvera, PE13 on Air and PC8
on both Z1 models. Send a level with `PUT /api/v1/sessions/{id}/inputs/board0/{pin}`, then release
the override with `DELETE`. Cover contacts report the lid state. Opening the cover does not guarantee a stop.

## Simulation limits

- The ESP32 radio, touchscreen and USB host are absent. The bench supplies the Z1 model at startup.
- Fast mode falls back to the community firmware and records `makera.fast_unsupported` as a process warning.
- The motor alarms apply to Carvera, Air and Z1 Pro. The open-loop Z1 has no servo fault inputs.
- The rotary fixture turns the stock about the X axis 25 mm above the table surface. Its home switch
  follows the axis position. Step delivery latency affects the angle at which the firmware detects
  the switch. Check the physical angle in the machine state after homing before indexing the part.
  The model approximates bed motion by moving the gantry in Y.
- The A1S and A1S ATC use substitute controllers. Treat their rack layout and tool cycles as estimates.
- Use folder cards. The firmware reads its built-in model settings and the bench writes card overrides in
  flat key-value form. The SmoothieV2 compatibility checker does not validate these settings.

## Building and checking

The firmware source belongs at `third_party/CarveraFirmware`. The build script checks its revision
against `[carvera]` in `firmware.lock`. Run `scripts/makera-build.sh` with a marked build scratch
directory. The remote native build needs OpenSSL development headers for the WebSocket handshake.
Keep both output executables next to the SmoothieV2 executable. Run `tests/e2e/makera_console.py`
through the remote test script to check all four controller profiles. Pass the marked scratch directory and
the returned release directory to `scripts/makera-test.sh`. The latter directory must contain the server,
simulator and the board launcher example under `examples/makera_check`.
Regenerate the machine definitions with `tools/machine_models/makera_templates.py`.

The commissioning tests start isolated servers and use fresh cards. All six profiles completed homing,
tool change and spindle startup. On the manual machines the test presses and releases the front button
in simulated time, registers tool 1 and runs the tool setter. The four firmware profiles also answered
HTTP and WebSocket requests.

The Carvera test used a 6 mm end mill on a 64 × 16 × 24 mm aluminium blank. The fixture started
at 0.837° and 0.9675° after homing in the two runs. The test subtracted each measured offset from
the requested relative move before running the same 40 mm pass. It measured 817.92 mm³ removed
at 0° and 1,608.56 mm³ at 90°. This checks indexed cutting with a calibrated fixture. It does
not establish absolute homing accuracy.

The x86-64 Carvera build used 1,060,047 bytes of text, 11,920 bytes of initialized data and 19,752 bytes
of zero-initialized storage. The Z1 build used 968,174, 11,664 and 22,280 bytes respectively. These are
host executable sections reported by `size`. They do not measure microcontroller flash or RAM.

See the [community source](https://github.com/Carvera-Community/Carvera_Community_Firmware),
[Carvera firmware](https://github.com/MakeraInc/CarveraFirmware),
[Z1 firmware](https://github.com/MakeraInc/MakeraZ1Firmware) and
[A1S machine comparison](https://www.thecraftycatsman.com/makera-a1s/).
