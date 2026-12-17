# Machine definitions

A machine definition describes the physical machine that smoothie-bench simulates: its axes, motors, kinematics, endstops, probes, tools and peripherals. It is data, not code: every machine, from a 3-axis mill to a printer, is one TOML file. This page is the first version (milestone M2) and covers what the simulator uses today.

## Where definitions live

- `<data_dir>/machines/<machine_id>.toml`: one file per machine. `smoothie-bench --simulate <machine_id>` loads it.
- `crates/bench_config/templates/<template_id>/`: the bundled templates, each a `machine.toml` plus the `config.ini` (and, for machines with heaters, `simulation.ini`) the generator writes for its board. Ten templates ship today, listed in [kinematics](kinematics.md#templates-and-limits) and on the Configuration page.

The Smoothie configuration is not part of the definition. Each board keeps its own `config.ini` on its SD card; the definition holds the physical facts and what each firmware pin means, and the compatibility checker compares the two.

## Top-level fields

| Field | Meaning |
| --- | --- |
| `schema_version` | Always `1`. |
| `machine_id`, `name`, `description` | Identity and labels. |
| `[kinematics]` | Cartesian, linear matrix (CoreXY and others), delta, rotary delta, SCARA, polar, five-axis: see [kinematics](kinematics.md). |
| `[[axes]]` | Logical axes (`x`, `y`, `z`, ...): `kind` (`linear` or `rotary`), `min`, `max`, `home_position`, `home_direction` (`min`, `max`, `none`), `max_speed`, `max_acceleration`. Units are mm, mm/s and mm/s². |
| `[[actuators]]` | Motors, by firmware index (0 alpha, 1 beta, 2 gamma, 3 delta, ...): `role` (`motion` on an axis, `coupled`, `extruder`, `auxiliary`), `steps_per_unit`, `unit`. Extruder T*n* is actuator `3 + n` (after the rotary axes on machines that have them, with a matching `tool_id`). |
| `[power_on]` | Where the machine physically is at boot (`actuator_positions`), whether it starts homed. The firmware assumes zero at boot; the bench keeps the real position separately. |
| `[tree]` | Links and joints of the 3D model (what moves what), with simple shapes for display. |
| `[[tools]]`, `[[peripherals]]` | Tool mounts, and spindles, lasers, extruders, heaters, fans with the firmware pins that drive them. |
| `[[inputs]]` | Every firmware input the bench drives: `pin`, `active_level` (electrical level when active), `kind` (endstop, probe or servo alarm). |
| `[[endstops]]`, `[[probes]]` | Where each endstop triggers, and the probe's tip and travel. |
| `[[workholding]]`, `[[cameras]]`, `[environment]`, `[[processes]]` | Table and fixtures, render cameras, scene, and the active process models (milling, probing, extrusion). |

Pins use SmoothieV2 names (`PD0`, `PI4!`, `PWM1_2`). A machine with one board may omit the board in pin references.

## How the bench uses a definition

1. The definition is validated when it is loaded. Errors (unknown references, duplicate ids, impossible limits, pin conflicts) stop the session; warnings are shown.
2. The board's `Declare` records (actuators, pins, steps per mm) are matched against the definition. Steps per unit at run time always come from the firmware.
3. Each step record commands an actuator. The frame can block that motion, and the [kinematics](kinematics.md) turn actuator positions into axis positions.
4. Endstops and probes are decided by the model, not by the firmware: when an axis reaches an endstop's trigger position the bench writes the input's level to the firmware. Homing therefore completes only if the definition and the board's `config.ini` agree.
5. The firmware's periodic full state is compared with the model; a mismatch raises a warning.

## Hitting the frame

Start the generic mill at Y = 299 mm and ask it to move another 4 mm. The table stops at 300 mm. Smoothie counts the full move, so you lose 3 mm. Ask for 1 mm back and the table moves to 299 mm. Further cuts stay 3 mm off until you home the machine. On a delta, one carriage can stall while the others keep moving. The resulting error depends on where you print.

The simulator checks each pulse against the axis range. Continuous rotary axes can wrap. A linear delta also has a radial limit. For delta carriages and rotary arms, you can set joint limits and actuator-based stops. A normal homing approach allows time for the firmware to read a switch. The model covers travel stops, without testing individual frame meshes against each other.

Sparks follow the struck joint. The view estimates contact from the moving face and the nearest facing part of the frame. Where the model has no matching stop, it uses the leading edge of the moving part. The synthesized knock depends on the equipment and travel span. Continued step pulses drive the chatter, while a servo trip leaves a short ring.

### Servo feedback

For a simulated machine with closed-loop drives, list the motor numbers on one shared input per board. Leave stepper motors out of the list. A pen lift or probe servo has no effect on motion feedback.

```toml
[[inputs]]
input_id = "servo_alarm"
pin = "PJ8"
active_level = true
kind = { servo_alarm = { actuators = [0, 1, 2] } }
```

The example uses a free pin on the simulated board. On contact the model drives the pin high and holds it there. Smoothie reads its halt input as active low, so the generated card configuration inverts the signal once. For an existing card, check the following section in `config.ini` before starting the session.

```ini
[kill button]
enable = true
pin = PJ8!
toggle_enable = true
unkill_enable = false
```

Restart the simulated board to release the fault and home the machine to restore alignment. The example templates use servo feedback on all three linear axes of the two Haas mills and on X and Y of the Epilog, Trotec and Universal lasers. These are simulation choices. Other templates default to open-loop motion. The builder includes feedback for axes with servo pulse calibration.

## Generating a board configuration

For an empty SD card, smoothie-bench writes a `config.ini` (and `simulation.ini` for heaters) generated from the definition: actuators with their steps per mm, endstops on the definition's pins, the probe, spindle or laser switches and their PWM timer sections. `smoothie-bench --simulate <machine_id> --board` does this for board0 under `<data_dir>/fleet/board0/sd/`; a card that already has a `config.ini` is never overwritten. Pass `--firmware <path>` to point at the built firmware (`out/firmware/smoothie-bench-firmware` in a source tree). The board is stored with `autostart = true`, so later starts with the same `--data-dir` bring it back without flags.

## Example

The full `mill_3axis_300` definition is `crates/bench_config/templates/mill_3axis_300/machine.toml`. An excerpt:

```toml
schema_version = 1
machine_id = "mill_3axis_300"
name = "Generic 3-axis mill 300 x 300"

[kinematics]
type = "cartesian"

[[axes]]
axis_id = "x"
kind = "linear"
min = 0.0
max = 300.0
home_position = 0.0
home_direction = "min"
max_speed = 100.0
max_acceleration = 1000.0

[[actuators]]
actuator = 0
role = { motion = { axis = "x" } }
steps_per_unit = 400.0
unit = "millimetre"

[[inputs]]
input_id = "x_min"
pin = "PD0"
active_level = true
kind = { endstop = { endstop_id = "x_min" } }

[[endstops]]
endstop_id = "x_min"
axis = "x"
end = "min"
input = "x_min"
config_instance = "minx"
trigger_position = 0.0
hysteresis = 0.05
position_basis = "axis"
```


## Inspect session state

`GET /api/v1/sessions/{id}/state` returns the latest snapshot. Add `?fields=axes,tool_pose` to select
members of its machine state. `GET /api/v1/sessions/{id}/state/history` returns retained machine samples.
Use `from_us`, `to_us`, `every_us` and `fields` to select the simulated time range, spacing and fields.
The server retains up to ten minutes of simulated time and 18,000 samples. A request outside the
retained range returns `416 range_not_available` with the available bounds.

`GET /api/v1/sessions/{id}/state/path` returns the tool tip in machine coordinates (mm) from
completed motion segments. Set `from_us`, `to_us` and `max_points` to restrict and downsample
the latest 250,000 retained points. The default response limit is 20,000 points. The Simulation
view offers a recent trail coloured by the process reported in live snapshots. **Show full path**
loads the retained simulator samples and **Back to live trail** returns to the live overlay.
`GET /api/v1/sessions/{id}/kinematic_tree` reads the definition loaded by the simulator.

`GET /api/v1/sessions/{id}` reports `machine_revision` when the definition came from the library.
A saved edit takes effect in a live session after `POST /api/v1/sessions/{id}/reload_definition`
while the session is held or waiting for a board. Reload rebuilds the machine and keeps the
workpiece. The session journal records the applied definition for recovery. Replays keep the
definition selected at their creation. The Simulation viewport reads that active definition from
`GET /api/v1/sessions/{id}/machine_definition`.

A session reset restores the active workpiece to its original stock. Send
`{"keep_workpieces":true}` to `POST /api/v1/sessions/{id}/reset` to reset only the machine state.

## Limits

- Definitions can be edited in the machine builder or as TOML files.
- One board per machine in a live session.
- After homing the bundled mill rests up to 0.05 mm outside its travel (endstop at the limit plus hysteresis) and shows `machine.out_of_travel` warnings; a known defect.

## Cutter wear between sessions

Wear counted in a session shows in the "Wear and use" panel. "Save wear to the tool library" stores it in the tool's `used_mm3` ("Life already used"), and later sessions start from it. Built-in tools cannot be changed; copy one into your own library first.

## Milling settings

A machine definition may hold a `[milling]` table, edited in the machine builder under Overview:

```toml
[milling]
crash_policy = "pause"   # default "continue": warn and keep running
tool_life_mm3 = 200000.0 # life of cutters that declare none; leave out so they never wear
```

A collision of the shank, holder, a fixture or the table always warns; with `pause` it also pauses the simulation. A tool's own life and the radius it loses when worn out are fields of the tool library.
