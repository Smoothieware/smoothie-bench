# Machine definitions

A machine definition describes the axes, motors, kinematics, endstops, probes, tools and peripherals that smoothie-bench simulates.

## Where definitions live

- The library reads a single file at `<data_dir>/machines/<machine_id>.toml` or a package directory at `<data_dir>/machines/<machine_id>/`. If both exist, the server reports an identity conflict. Keep the original outside the library while testing a converted copy.
- `crates/bench_config/templates/<template_id>/` contains each bundled machine's `machine.toml`, board `config.ini` and optional `simulation.ini`.

The Smoothie configuration is not part of the definition. Each board keeps its own `config.ini` on its SD card; the definition holds the physical facts and what each firmware pin means, and the compatibility checker compares the two.

## Split a machine definition

With the current `smoothie-bench-cli` on your path, run these commands from the repository root. Choose a destination that does not exist.

```sh
smoothie-bench-cli package split crates/bench_config/templates/mill_3axis_300/machine.toml mill
smoothie-bench-cli package check mill
```

The first command leaves the original intact and creates four files in `mill/`. Read `machine.toml` for joints, attachments and settings, `geometry.toml` for visible parts and `collision.toml` for contact shapes. Each shape list uses the corresponding mechanical link's identifier. The converter reads the directory back and compares it with the original definition.

The second command checks the three files against the hashes in `manifest.toml` and reassembles the definition. On success it prints the machine identifier, path and link count. If a file changed, keep the edited copy and repeat the conversion into a fresh directory to compare them.

These commands cover the definition only. External meshes, libraries and board files stay in their original locations. The check cannot establish whether those dependencies are available or the machine runs correctly.

## Generate an offline assembly

On Linux, use Python 3.11 with the packages in `tools/cad-worker/requirements.txt` and Bubblewrap (`bwrap`) with user namespaces enabled. From the repository root, use the directory created above.

```sh
smoothie-bench-cli package pose mill | python3 -B tools/cad-worker/cad.py build millcad
```

The command prints the revision directory under `millcad/`. Open `assembly.step` in a CAD viewer. The occurrence names in `assembly.map.toml` identify the link that moves each part. The display copy in `cache/assembly.glb` uses metres and a vertical Y axis. Mechanical coordinates use millimetres and a vertical Z axis.

The worker also writes `cache/assembly.medium.glb` and `cache/assembly.coarse.glb`. Full, medium and coarse request chord tolerances of 0.05, 0.20 and 0.80 mm and angles of 10°, 20° and 40°. These settings describe the tessellation request. Measure the resulting surface if you need a guaranteed tolerance.

Repeat the command to reuse a verified revision. If any display copy is missing, the worker tessellates the STEP file again. If the STEP file has been edited, the worker stops to preserve those edits. Choose a fresh output directory to compare a regeneration. This offline conversion does not change the workshop or start firmware.

### Import a mesh offline

Run `python3 -B tools/cad-worker/cad.py import part.stl part-output --unit mm` with a fresh destination. Specify `mm`, `cm`, `m` or `in` for STL and OBJ. GLB and 3MF supply their own units. Check the reported size in millimetres and triangle count before placing the part.

For a textured OBJ, supply each material library and diffuse texture explicitly. Keep them under the OBJ folder. For example, run `python3 -B tools/cad-worker/cad.py import mount.obj mounted --unit mm --asset surface.mtl --asset paint.png`. The converter accepts local PNG or JPEG diffuse textures. Unsupported texture channels require review. The output keeps original files in `models/` and the display copy in `cache/assembly.glb`.

## Contribute machine geometry

Look for the manufacturer's downloadable assembly and any open hardware release for the exact revision. Record the part number, URL, revision, retrieval date, file hash, units, licence and attribution. Check source and derivative redistribution rights separately. Keep restricted files local. Verify dimensions against independent drawings, including mounting points, tool axis and usable travel. Record conflicting measurements before adjusting any limits.

When no matching geometry is available, document which releases you checked. Cite the measurements used for a reconstruction and identify estimated features. Keep the controller and simulated features documented separately.

For a procedural example, use the same Python environment as the offline assembly worker. Run these commands from the repository root with fresh output directories.

```sh
python3 -B tools/cad-worker/cad.py recipe tools/cad-worker/examples/rails.toml rails
python3 -B tools/cad-worker/cad.py recipe tools/cad-worker/examples/guide.toml guides
python3 -B tools/cad-worker/cad.py recipe guides/geometry.toml disconnected --components guides/components
```

The [single rail](../tools/cad-worker/examples/rails.toml) uses a named length and a centred box. The [paired guide](../tools/cad-worker/examples/guide.toml) places two copies of a designer schematic. The worker checks the pinned digest against the [component index](../crates/bench_config/components/catalogue-1.toml). The third command reads the copied component file. Both guide assemblies should contain four occurrences and the same display mesh.

Recipe dimensions use millimetres. Angles use degrees. A parameter can be a number or a table with `unit`, `min`, `max` and `default`. The worker supports centred primitives, linear or rotational extrusion, ordered Boolean operations, pivot rotation, mirror and uniform scale. Use `count` and the zero-based index `i` to repeat an occurrence. These standalone recipes differ from the link arrays in a split definition.

### Combine an imported rail and a generated carriage

Use the single rail created above. The example copies the original into a fresh source folder and names it by its SHA-256 digest. The generated carriage sits on the rail's top face, 10 mm above its centre.

```sh
python3 -B tools/cad-worker/examples/slide.py rails/assembly.step slide-source
python3 -B tools/cad-worker/cad.py recipe slide-source/geometry.toml slide-built
```

Expect two occurrences in `slide-built/assembly.map.toml`, one on `frame` and one on `slide`. The output keeps the original in `models/` and writes the combined assembly to `assembly.step`. The `import_step` operation accepts one solid. Separate multi-solid assemblies by moving frame before using this operation. A changed input requires a new digest.

## Exchange definitions

The server's machine bundle contains the split definition and a manifest. Import checks the names, sizes and hashes of carried dependencies before resolving the geometry. Older single-file bundles remain readable. A definition bundle does not capture an active session, full card, or the offline assembly directory. Preserve those separately.

## Test migration on an isolated installation

Use Linux with a filesystem that supports atomic directory exchange. Work on an offline copy containing `machines/` and `fleet/`. Keep its board directories separate from any running installation. From the repository root, set `COPY` to the absolute path of that copy and `CLI` to the absolute path of the matching `smoothie-bench-cli` executable.

```sh
python3 -B tools/machine_packages/migrate.py preview --root "$COPY" --cli "$CLI"
python3 -B tools/machine_packages/migrate.py apply --root "$COPY" --cli "$CLI"
python3 -B tools/machine_packages/migrate.py rollback --root "$COPY" --cli "$CLI"
```

Preview lists identities, board associations and estimated space. Apply takes the server's fleet lock, verifies the staged definitions and exchanges the machine directories. Look for `verified`. The journal in `.machine-migration.json` identifies the retained revision. Repeat the interrupted command with the same executable to resume.

Rollback returns `rolled_back` after restoring the original machine files. It leaves board files and current card contents alone. If either machine revision has changed, automatic rollback refuses to overwrite edits. Preserve both directories and compare them before proceeding.

## Exchange a saved machine offline

Use the isolated copy and executable from the migration example. Set `MACHINE` to a saved machine ID, `ARCHIVE` to a new ZIP path and `NEW` to a directory that does not yet exist.

Choose `design` for the definition alone or `config` to include board settings and the card's configuration files. The `full` example includes the entire card, which may contain private jobs and credentials. Synchronize image cards before export. Inspect the preview file list before sharing an archive.

```sh
python3 -B tools/machine_packages/portable.py --cli "$CLI" preview "$COPY" "$MACHINE" --mode full
python3 -B tools/machine_packages/portable.py --cli "$CLI" export "$COPY" "$MACHINE" "$ARCHIVE" --mode full
python3 -B tools/machine_packages/portable.py --cli "$CLI" restore "$ARCHIVE" "$NEW"
```

Restore reports the machine ID and destination. Restored boards have automatic startup disabled. Keep the original installation until you have checked the restored machine, settings and jobs. Keep workshop state separately.

For an uploaded mesh at `meshes/<machine>/<id>.glb`, put a redistribution record beside it as `<id>.rights.toml`. Use the full lowercase SHA-256 digest in the `sha256` string. The first 32 digits must match the upload ID. Supply nonempty strings for `author`, `source`, `licence` and `notice`. Include the required attribution and licence text in the notice. Set `redistribute = true` only after verifying permission for the specific bytes and intended distribution. The offline tool checks the record and digest. It rejects missing records and meshes that reference external buffers or images.

## Top-level fields

| Field | Meaning |
| --- | --- |
| `schema_version` | Single-file definitions use 1 or 2. Version 3 requires the adjacent geometry, collision and manifest documents. |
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
