# Fast board emulation

smoothie-bench has two ways to emulate a Smoothieboard:

- **Exact** (the default) runs the real SmoothieV2 firmware compiled for the PC, one process per board, and streams every step pulse to the machine simulator.
- **Fast** runs `smoothie-bench-fastboard`, a Rust re-implementation of the board. It reads the same `config.ini`, parses and plans the G-code itself, answers on the same HTTP and WebSocket ports with the firmware's texts, and reports motion to the simulator as whole planned moves instead of single steps.

Use Fast to drive host software (smoothie-control, senders, scripts) against many machines without paying for the emulated firmware and per-step material removal. Use Exact when the question is what the firmware itself does: Fast imitates the firmware and is not proof of firmware behaviour.

## Switching mode

Open **Settings → Board emulation** and choose Exact or Fast. The change applies at once: smoothie-bench restarts every running board in the new mode (a new board generation; the SD card, ports and machine stay). There is no need to restart smoothie-bench. The board list shows each board's mode ("exact firmware" or "fast board").

The same setting through the API or the environment:

```
curl -X PATCH http://127.0.0.1:9000/api/v1/settings -H 'Content-Type: application/json' -d '{"boards":{"emulation":"fast"}}'
SMOOTHIE_BENCH__BOARDS__EMULATION=fast smoothie-bench ...
```

`GET /api/v1/boards/{board}/status` reports `"emulation": "exact"` or `"fast"`. `boards.fastboard` overrides the path of the fast board executable (default: next to the `smoothie-bench` executable).

## What the fast board does

- **Console**: the WebSocket `/command` console and the HTTP API answer like the firmware: `ok` rules, `M114` and its variants, `?` status, `$G`, `$#`, `$H`, `$X`, `M999`, `version`, `help`, `get pos`, `get temp`, `M115`, `M119`, `M500`/`M503`, halt and kill-button behaviour, GRBL mode.
- **SD card and files**: `ls`, `cd`, `cat`, `rm`, `mv`, `cp`, `mkdir`, `md5sum`, `truncate`, `/upload`, `M20`/`M23`/`M24`/`M25`/`M26`/`M27`/`M32`, `play`, `progress`, `abort`, `suspend`, `resume`, and the read-only `/demo` volume ([Demo G-code](demo-gcode.md)).
- **Motion**: a port of the Smoothie planner (acceleration, junction deviation, the 31-block queue and its back-pressure on `ok`), arcs, work coordinate systems, offsets, `G92`, `G28`/`G28.1`, Cartesian, CoreXY, CoreXZ, linear delta, rotary delta and Morgan SCARA kinematics with their segmentation.
- **Modules**: endstops and homing, Z probe (`G30`, `G38.x`), switches, spindle and laser PWM, extruders, temperature control with the host firmware's thermal model (`M104`/`M109`/`M140`/`M190`/`M105`, PID and bang-bang, runaway checks), kill button.
- **Inputs**: endstops and probes stay owned by the bench machine model, through the same homing and probing handshakes as the firmware.

## Records sent to the simulator

A fast board uses the same record channel as the firmware with one more record kind, **Move** (kind 17): a start time, an actuator mask, a duration, an acceleration shape and the step count of each moving actuator. A move never spans an acceleration phase change, so the simulator rebuilds the exact position at any instant; step totals per actuator stay exact, so the State keyframe checks keep working. Recordings of fast boards replay like any other recording.

## Known differences from the firmware

Commands it does not emulate are reported with the stable warning code `fastboard.unsupported_command` on the board's console and in its diagnostics, never shown as working:

- `M303` PID autotune;
- `M425` backlash compensation, `M665` arm solution options;
- `G28.7` slaved-axis homing, SCARA homing;
- `G29`/`G31`/`G32` probe strategies (levelling and calibration);
- `get fk` / `get ik`, and shell commands it does not know;
- sigma-delta switch output is approximated by its mean duty.

Other differences:

- Heater outputs are on while their duty is above 0 instead of toggling at 2 kHz, and the thermal model integrates the mean duty: transition counts are lower. At full power both boards heat at the same rate.
- The time to reach a temperature under PID control can differ by up to about 10 %: on `corexy_printer_250` the hot end reaches 205 °C in 94.1 s on the firmware and 101.3 s on the fast board, counted from the heating onset; both are equal up to 150 °C, while the heater is fully on. The probable cause, found with a model of the controller rather than measured on the boards, is that the firmware's default PID (`d_factor` 200) reacts strongly to the instant at which each temperature sample is taken. The firmware refreshes its simulated thermistor on a 10 ms task of arbitrary timing and on every heater pin change, so its value can be a few milliseconds old while the heater is fully on or off; the fast board always reads the current value. In that model the same controller reaches 205 °C in 92.5 to 101.2 s depending only on that timing, with fresh samples at the slow end. An `M109` may therefore wait a few seconds longer on a fast board.
- `max31855` sensors are a dummy sensor (reported unsupported).
- Outside homing, hard limits and the kill button react to input changes from the bench instead of being polled every millisecond; the debounce timing can therefore differ by up to one poll interval.
- During homing both boards check endstops on the firmware's 10 ms grid, so a homing approach runs up to 0.1 mm past the trigger at the default 10 mm/s slow rate. When a machine's endstop triggers exactly at the end of its travel, that overshoot is lost against the frame, so in both modes the simulator's positions can be up to 0.1 mm off the board's own.
- `ls` lists in name order; the long listing reports a fixed free space.
- The HTTP server refuses `..` in URLs.

## Measurements

Measured on 2026-12-17 (rerun after the idle-pacing fix) on one core of a desktop PC (the processes pinned to one CPU), debug builds, with the board tests in `crates/bench_boards/tests/fast_live.rs` and `fast_bench.rs` and the simulator test `crates/bench_simulator/tests/fast_face_pocket.rs`. Every program ran on both boards from the same `config.ini`, and each comparison checked that both boards ended with the same step totals on every actuator and the same `M114` and `$#` answers.

The exact firmware is paced to real time: it runs one simulated second per wall-clock second, so its wall time follows the length of the program. The fast board runs as fast as the bench grants simulated time. Wall times are the range over the runs made that day (the fast board's few milliseconds vary with scheduling). CPU time is the board process's user and system time; Linux counts it in 10 ms ticks, so "< 10" means it stayed below one tick.

| Workload | Measure | Exact firmware | Fast board | Ratio |
|---|---|---|---|---|
| Boot (any machine) | wall time to the first answer | 28.7–35.0 s | 1.02–1.14 s | about 29× |
| | board CPU time | 1.77–2.00 s | < 10 ms | > 175× |
| Mill face and pocket (`mill_3axis_300`, 17.7 s of motion) | wall time | 23.4–26.6 s | 8–21 ms | over 1000× |
| | board CPU time | 1.69 s | < 10 ms | > 165× |
| | records sent to the simulator | 76,799 (60,000 steps) | 1,081 (928 moves) | 71× fewer |
| | bytes sent to the simulator | 1,505,343 | 27,628 | 54× fewer |
| | motion time | 17.700 s | 17.701 s | equal (0.001 %) |
| FDM cube (`corexy_printer_250`, `M109` heat-up, 20 layers) | wall time | 137.7–164.9 s | 44–296 ms | over 450× |
| | board CPU time | 11.1 s | 20 ms | 550× |
| | records sent | 185,436 | 7,991 | 23× fewer |
| | bytes sent | 4,424,644 | 181,286 | 24× fewer |
| | hot end 25 → 205 °C under PID, from heating onset | 94.1 s | 101.3 s | 7.7 % longer (see Differences) |
| | motion time | 28.740 s | 28.750 s | 0.03 % apart |
| Laser raster (`laser_co2_600`, 40 lines with varying power) | wall time | 80.0–89.9 s | 16–30 ms | over 2600× |
| | board CPU time | 6.21 s | < 10 ms | > 620× |
| | records sent | 229,416 (35,650 laser power) | 6,140 (1,953 laser power) | 37× fewer |
| | bytes sent | 4,839,006 | 145,155 | 33× fewer |
| | motion time | 71.965 s | 72.161 s | 0.27 % apart |
| Idle board (20 simulated seconds) | wall time | 20.7 s | 2 ms | |
| | board CPU per simulated second | 74 ms | < 0.5 ms | > 140× |
| Home, move to X30 Y15 Z-4 and read `M114.2` through the server (`mill_3axis_300`) | wall time until the simulator shows the axes there | 8.3–12.9 s | 2.9 s | 3–4.5× |
| Probe `G38.2 Z-1` onto stock through the server | wall time / contact Z | 4.6–8.7 s / -4.250 to -4.253 | 1.1–1.4 s / -4.250 to -4.253 | 4–6×, contacts within 0.003 mm |
| Idle board after homing, seen by the server | packets per second between board and simulator | 18–30 | 165–178 | |
| Switching a running board from Exact to Fast | time until the fast board answers | | 0.33–0.41 s (0.35 s in the last run) | |

The home-and-move figure is small because the test client waits 300 ms of silence after each of its five console lines, and homing exchanges handshakes with the simulator; most of the fast board's 2.9 s is that waiting.

The machine simulator replays the face and pocket recordings into a 12 × 12 × 5 mm stock (best of three, debug build):

| Resolution | Measure | Exact recording | Fast recording | Ratio |
|---|---|---|---|---|
| Full | events | 60,259 | 998 | 60× fewer |
| | replay time | 1,160 ms | 71 ms | 16× faster |
| | removed volume (analytic 256.549 mm³) | 256.120 mm³ | 256.300 mm³ | both within 0.2 % |
| Optimized | replay time | 290 ms | 7.8 ms | 37× faster |
| | removed volume | 161.920 mm³ | 161.920 mm³ | equal |

Optimized mode keeps coarse cells away from the tool and the view, so its volume is below the analytic value in both modes; switching to Full refines it to the full-resolution result.

The laser raster's motion takes 0.27 % longer on the fast board than on the firmware, although the step totals and answers are equal. The cause has not been found yet; treat laser job durations from a fast board as approximate.
