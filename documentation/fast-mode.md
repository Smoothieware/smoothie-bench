# Fast board emulation

smoothie-bench has two ways to emulate a Smoothieboard:

- **Exact** (the default) runs the real SmoothieV2 firmware compiled for the PC, one process per board, and streams every step pulse to the machine simulator.
- **Fast** runs `smoothie-bench-fastboard`, a Rust re-implementation of the board. It reads the same `config.ini`, parses and plans the G-code itself, answers on the same HTTP and WebSocket ports with the firmware's texts, and reports motion to the simulator as whole planned moves instead of single steps.

Use Fast to drive host software (smoothie-control, senders, scripts) against many machines without paying for the emulated firmware and per-step material removal. Use Exact when the question is what the firmware itself does: Fast imitates the firmware and is not proof of firmware behaviour.

## Switching mode

Open **Settings → Board emulation** and choose Exact or Fast. The change applies at once: smoothie-bench restarts every running board in the new mode (a new board generation; the SD card, ports and machine stay). There is no need to restart smoothie-bench. The board list shows each board's mode ("exact firmware" or "fast board").

The setting applies to Smoothieboards. Machines configured with a Makera controller run their own firmware in Exact mode even when Fast is selected.

The same setting through the API or the environment:

```
curl -X PATCH http://127.0.0.1:9000/api/v1/settings -H 'Content-Type: application/json' -d '{"boards":{"emulation":"fast"}}'
SMOOTHIE_BENCH__BOARDS__EMULATION=fast smoothie-bench ...
```

`GET /api/v1/boards/{board}/status` reports `"emulation": "exact"` or `"fast"`. `boards.fastboard` overrides the path of the fast board executable (default: next to the `smoothie-bench` executable).

## What the fast board does

- **Console**: the WebSocket `/command` console and the HTTP API answer like the firmware: `ok` rules, `M114` and its variants, `?` status, `$G`, `$#`, `$H`, `$X`, `M999`, `version`, `help`, `get pos`, `get temp`, `M115`, `M119`, `M500`/`M503`, halt and kill-button behaviour, GRBL mode.
- **SD card and files**: `ls` (directory order and the host disk's free space, like the host firmware), `cd`, `cat`, `rm`, `mv`, `cp`, `mkdir`, `md5sum`, `truncate`, `/upload`, `M20`/`M23`/`M24`/`M25`/`M26`/`M27`/`M32`, `play`, `progress`, `abort`, `suspend`, `resume`, and the read-only `/demo` volume ([Demo G-code](demo-gcode.md)).
- **Motion**: a port of the Smoothie planner (acceleration, junction deviation, the 31-block queue and its back-pressure on `ok`), arcs, work coordinate systems, offsets, `G92`, `G28`/`G28.1`, Cartesian, CoreXY, CoreXZ, linear delta, rotary delta and Morgan SCARA kinematics with their segmentation, `M665` arm options, `get fk`/`get ik`, SCARA homing.
- **Modules**: endstops and homing, Z probe (`G30`, `G38.x`, and the three-point, cartesian grid, delta grid and delta calibration strategies with `G29`/`G31`/`G32`, `M370`/`M374`/`M375`, `M557`, `M561`, `M565`, `M666`, the grid files and bed-levelling compensation), switches, spindle and laser PWM, extruders, temperature control with the host firmware's thermal model (`M104`/`M109`/`M140`/`M190`/`M105`, PID and bang-bang, `M303` autotune, runaway checks; `max31855` sensors read like on the host firmware, where no thermocouple chip is simulated: 0 °C, then an unreliable reading), backlash compensation (`M425`), kill button.
- **Inputs**: endstops and probes stay owned by the bench machine model, through the same homing and probing handshakes as the firmware.

Switch outputs configured as `sigmadeltapwm` follow the firmware’s 2 kHz modulation. For example, `M106 S128` on a fan with a maximum value of 255 produces a 50% duty cycle. Fast schedules each output transition and emits a pin record when the level changes. A steady output requires no periodic work.

The `thermistors` console command lists predefined thermistors when the board has a configured temperature control.

Enter `le` on the WebSocket console to edit a command before sending it. Use the arrow keys to move or recall a command, Home and End to jump, and Delete or Backspace to correct text. Each connection keeps its own history of 16 distinct commands. Control-D exits the editor. The `dl` command requires USB, so both modes refuse downloads on the network console. Use `/upload` to send a file.

## Records sent to the simulator

A fast board uses the same record channel as the firmware with one more record kind, **Move** (kind 17): a start time, an actuator mask, a duration, an acceleration shape and the step count of each moving actuator. A move never spans an acceleration phase change, so the simulator rebuilds the exact position at any instant; step totals per actuator stay exact, so the State keyframe checks keep working. Recordings of fast boards replay like any other recording.

## Edit a file on the board

Use the board console with motion idle and heaters off. For example, enter `ed /sd/source.txt /sd/saved.txt` with an existing source and a new destination. At the `>` prompt, `i/start /` inserts a prefix, `m` moves down one line and `f/beta/s/gamma/` replaces a match. Type `%c` to save and exit, `%h` for help or Control-C to cancel. The original stays unchanged.

Fast builds the same Edinburgh Compatible Context Editor as Exact from `third_party/SmoothieV2/Firmware/src/libs/ecce.cpp` at the revision in `firmware.lock`. Building Fast requires that checkout and a C++17 compiler. Each Fast session starts an isolated copy of the editor. Fast publishes the destination on successful save, so another client cannot inspect a partially written destination. The native editor opens the destination at entry.

## Reading probe timing

The machine can touch the workpiece before the board sees the signal. Compare the contact time with `applied_at_us` (when the board received the level) and `first_read_at_us` (when a module first sampled it). Both timestamps use simulated microseconds. A pulse that disappears between samples can have an application time and no read time. A read does not prove that the motor stopped at that instant.

In a six-fork mill run with a 40 mm setter, both probes touched the same surface. Exact stopped at −55.0000 mm and Fast at −55.0025 mm. The host used the reply to set both cuts. Use Exact when one step matters to your probing routine.

## Known differences from the firmware

Fast reports unimplemented commands with the warning code `fastboard.unsupported_command`.

For paired motors, use trailing A, B or C slots with matching internal TMC drivers and microsteps. Fast mirrors the primary motor’s steps. With the primary homed, `G28.7 X0` seeks the secondary X switch and returns by the distance travelled. With a positive X trim set by `M666`, `G28.7 X1` backs off by that trim instead. A missing contact ends the search after 20 mm. Fast tests cover contact and positive trim with a simulated switch. Native contact timing, negative trim and physical alignment remain unverified.

With `limit_enable` set on the simulated secondary homing switch, the pinned native process exited during startup on the paired mill fixture. With it disabled, all 13 paired replies matched across the missing, already active and never triggered switch cases.

Use HTTP upload for file transfers. The pinned native build rejects a valid YMODEM header. Fast supports `ry` negotiation, rejection and cancellation. With a paced host both boards resumed normal commands after cancellation. Without pacing, Fast exhausted retries before the second cancellation in the test.

The commands `flash`, `dfu`, `qspi`, `msc`, `break` and `reset` print the same refusal as the host firmware.

On the desktop and bench lathes, `rpm` reports spindle speed. Exact measures the time between index pulses and returns just the number. Fast estimates speed from quadrature counts and appends `ok`. Both use the measured speed and the pitch in `G33 K… Z…` to calculate the Z feed. Fast rejects `G33.1`, which uses the firmware’s encoder-following step interrupt.

Other differences:

- `M374.1` deletes the grid file on the fast board, as a real board does; the bench's exact build only redirects `fopen` to the SD folder, so there the file survives.
- Heater outputs: the thermal model inside the fast board follows the firmware's real 2 kHz sigma-delta switching, but the heater pin is reported to the simulator as on while any modulation is applied, instead of 2000 pin records a second. Transition counts on the heater pin are therefore lower.
- Heat-up under PID control matches closely: on `corexy_printer_250` the hot end passes 100, 150, 180, 200 and 205 °C at 24.09, 43.06, 62.45, 87.43 and 94.11 s on the firmware and at 24.09, 43.03, 62.70, 87.48 and 93.92 s on the fast board, counted from the heating onset. The few tenths of a second come from when each temperature sample is taken: the firmware refreshes its simulated thermistor on a 10 ms task of arbitrary timing, the fast board reads the current value.
- Time: both boards receive simulated time in grants from the bench (100 ms when idle). The fast board runs a whole grant at once, the firmware at most in real time, so the fast board can be up to one grant ahead when the next command arrives: right after `M104`/`M140`, an `M105` may already show heater power where the firmware still shows `@0`.
- For `M303` heater autotuning, use Exact. In ten paired hot-end trials, Exact reported oscillation periods from 2.651 to 3.003 s and Fast reported 2.650 or 2.700 s. The integral gains differed by more than 20% in one trial. Fast waits 50 ms of simulated time per iteration. Exact uses five 10 ms task delays and handles queries between them.
- Fast samples the kill input every 200 ms, including when it is already held at power-on. A short pulse between samples can go unread. The two clocks can sample the same press at different times. Fast immediately reasserts an already latched toggle on an explicit unhalt.
- With `limit_enable` set, Fast checks hard limits every 10 ms while the associated motor moves. A switch already held at startup can stop a later move. A pulse entirely between samples can pass unnoticed. Both modes use the configured debounce interval. In a paired test with 20 ms debounce, Exact stopped after 0.025 mm and Fast after 0.045 mm. Both rejected further motion until reset. Use Exact for timing-sensitive tests.
- During homing both boards check endstops on the firmware's 10 ms grid, so a homing approach runs up to 0.1 mm past the trigger at the default 10 mm/s slow rate. When a machine's endstop triggers exactly at the end of its travel, that overshoot is lost against the frame, so in both modes the simulator's positions can be up to 0.1 mm off the board's own.

## Milling replay on 2026-12-21

Fast can group straight cuts for up to 250 ms once spindle speed settles. The previous limit was 100 ms. A cut can therefore appear up to 150 ms later in simulated time. The 5 mm length limit, corner checks and sensor sampling stay the same.

We interleaved five runs per version on one core using the same pocket recordings. The median Exact-to-Fast replay ratio rose from 13.5× to 18.3× at Full and from 19.1× to 21.0× at Optimized. The slowest revised ratios were 10.1× and 18.8×. These timings exclude the board and display. Final material intervals matched the previous Fast results along all three axes at 0.1 and 0.05 mm pitch. At Full and 0.1 mm, Exact removed 256.200 mm³ and Fast removed 256.300 mm³. Use Exact for intermediate cut timing and fine detail.

## What matched on 2026-12-20

Fast keeps a bead open when a continuous extrusion move has a short interval with no whole extruder step. It can group up to 300 ms of simulated continuous feed, so the display can lag the nozzle. On a hollow 3 mm square with 20 layers at 0.05 mm workpiece pitch, the Full volume difference fell from 12.3% to 0.66% across captures. The final volumes were 19.47 mm³ in Exact and 19.60 mm³ in Fast. Comparing material intervals on each axis gave 3.30–4.31% disagreement relative to their union. Volume alone hides local shape errors.

In six release replays of a fresh recording of that print, Full reached 10× in three trials (7.22–14.73×, median 10.09×). Optimized reached it in all six (15.94–19.89×, median 19.68×). The Full volume difference was 0.76%. Directional disagreement ranged from 3.23% to 4.19%. These timings cover material replay. A paced session with tool changes and probing can run much closer to real time.

The target is at least 10×. Replaying recorded motion through the simulator on one core gave these wall-time ratios. They exclude board execution and live rendering.

| Workpiece | Full median | Full trials ≥10× | Optimized median | Optimized trials ≥10× |
|---|---:|---:|---:|---:|
| Pocket | 12.40× | 10/10 | 18.25× | 10/10 |
| Hollow print | 11.17× | 20/30 | 16.48× | 30/30 |

Full printing ranged from 5.46× to 22.01×. Choose Optimized for repeated previews. Use Exact for checking local detail or firmware behaviour.

Use Fast for repeated host checks and previews when these measured differences fit the job. Keep Exact for stop timing, edge contacts and firmware decisions. None of the following measurements guarantees an error bound on another program.

On a 20 mm move at 300 mm/min, the test pressed the simulated kill button at 1 mm. All ten trials per mode stopped and refused another move. Additional travel ranged from 0.005 to 0.615 mm in Exact and 0.375 to 0.850 mm in Fast. The button polling period matches, but the time from the press to the next poll varies. Neither mode predicts a physical machine's stopping distance.

On the archived 12 × 12 × 5 mm pocket job at 0.05 mm pitch, Fast removed about 0.070 mm³ more than Exact from the horizontal ray measurements and 0.060 mm³ more from the vertical rays. These are independent estimates of the same volume. In each direction between the two sampled surfaces, 95% of the nearest-point distances were below 0.0014 mm. The largest distance was 0.050 mm. Unchanged surfaces count in those statistics. Refining Optimized from its operation history reproduced Full for that comparison.

In the single-core release run the board took 27,538 ms in Exact and 6 ms in Fast for the face-and-pocket program after boot. The laser raster took 91,259 ms and 46 ms respectively. The raster produced 35,650 duty records in Exact and 1,969 in Fast. These wall times include board pacing and exclude workpiece replay. The printer timed out in Exact during the combined run and passed in isolation with the same timeout.

Of 904 paired console replies, 877 matched as received by the console test. The other 27 passed its normalization rules. They included clock, memory, network, raw homing counts, heater readings and tuning results. Use Exact for those values and for clients that depend on the precise reply text.

On the CoreXY plotter, the 2 mm felt marker drew 80.012 mm in Exact and 79.975 mm in Fast for two lines totalling 80 mm. Both used the marker colour after the hand tool change fix. These lengths describe one drawing. They do not bound the error on other paths.

The board test sent a 1 mm relative X move and return on fresh cards without simulator input overrides. On 22 templates the replies and all actuator totals matched. Eight more matched on refusal with no travel. Two delta machines required homing. Six machines had a held kill input that Fast previously missed. This test does not establish motion accuracy on the eight machines that refused the command. Six Makera templates run only in Exact.

In a separate Machine View test with a 3 mm end mill, Exact removed 115.580 mm³ and Fast removed 115.474 mm³. At a depth of 1 mm, Fast left material at four sample points that Exact cleared on a 0.1 mm grid. At 3 mm depth both sections agreed. The two cuts used the same program in separate workshops. For a question about a specific boundary, probe trigger or firmware response, repeat the job in Exact.

## Remote comparison on 2026-12-19

The remote build service compiled and tested the same source snapshot on ni-vm. The board tests sent the programs through the network console, compared final actuator totals and query answers, and counted the records on the simulator channel. Board wall time excludes boot. The test clock grants simulated time ahead of wall time, so these figures describe automated host testing. Live workshop playback also depends on its clock, the renderer and client delays.

| Workload | Exact wall time | Fast wall time | Speedup | Exact / Fast records |
|---|---:|---:|---:|---:|
| Face mill and pocket | 22.236 s | 15 ms | 1,482× | 78,443 / 1,066 |
| Print 20 layers including heat-up | 129.134 s | 121 ms | 1,067× | 199,428 / 7,393 |
| Laser raster | 76.748 s | 56 ms | 1,371× | 233,852 / 6,076 |
| Idle for 20 simulated seconds | 19.805 s | 10 ms | 1,981× | |

Boot took 26.66–27.70 s in Exact and 1.04–1.06 s in Fast on the three program runs. The hot end reached 205 °C after 95.08 simulated seconds in Exact and 93.92 in Fast. Laser motion took 71.965 and 71.980 simulated seconds respectively. Each figure comes from one program run on a shared host.

The machine simulator then replayed recorded milling moves into identical stock. At Full resolution, Exact took 2,768 ms and removed 256.120 mm³. Fast took 152 ms and removed 256.300 mm³. Both were within 0.2% of the analytic 256.549 mm³. At Optimized resolution, both removed 161.920 mm³ and took 725 ms and 34.5 ms respectively. Times are the best of three runs. Replaying the Fast recording with one and eight edit threads produced identical checksums.

A separate release-build run switched a running Smoothieboard from Exact to Fast in 454 ms and then back to Exact on the same ports. Homing and moving through the server took 7.878 s in Exact and 2.847 s in Fast. Probing the stock took 2.930 s and 1.206 s respectively, with both boards reporting Z = −4.253 mm. An idle Fast board exchanged 177 packets/s with the simulator after homing, versus 30 packets/s in Exact. Release milling replay took 1,261 ms versus 122 ms at Full resolution and 891 ms versus 50 ms at Optimized resolution.

The release build with sigma-delta switch support also ran the three board workloads. The mill took 23.678 s in Exact and 11 ms in Fast, the printer took 129.995 s and 95 ms, and the laser took 75.949 s and 49 ms. The mill produced 77,651 versus 1,066 records, the printer 197,092 versus 7,393, and the laser 234,342 versus 6,076. All three comparisons passed the actuator-total and console-answer checks. A separate switch regression compared the scheduled pin levels against the tick-by-tick algorithm for all 256 duty settings.

## Measurements from 2026-12-17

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
| | board CPU time | 10.7 s | 10 ms | about 1000× |
| | records sent | 188,267 | 7,391 | 25× fewer |
| | bytes sent | 4,514,535 | 168,059 | 27× fewer |
| | hot end 25 → 205 °C under PID, from heating onset | 94.11 s | 93.92 s | 0.2 % apart |
| | motion time | 28.740 s | 28.747 s | 0.02 % apart |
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
