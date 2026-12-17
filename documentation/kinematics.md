# Kinematics

The kinematics of a machine turn motor positions into positions of the machine's parts. They are part of the [machine definition](machine-definitions.md) (`[kinematics]`), and must describe the same geometry as the `arm_solution` of the board's `config.ini`.

## Supported machines

| `type` | Machine | Board `arm_solution` |
| --- | --- | --- |
| `cartesian` | One motor per axis | `cartesian` |
| `linear_matrix` | CoreXY, CoreXZ, H-bot and other linear couplings | `corexy`, `corexz` or `cartesian`, according to the matrix |
| `delta` | Linear delta (three towers) | `linear_delta` |
| `rotary_delta` | Rotary delta (three motor arms) | `rotary_delta` |
| `scara` | Morgan dual-arm SCARA | `morgan` |
| `polar` | Radius, turning table, Z | `cartesian` (the board does not know the machine is polar) |
| `five_axis` | Trunnion, tilting head, or head and table | `cartesian` |
| `custom` | A linear matrix with its own part tree | simulator only |

CoreXZ limit: the pinned firmware cannot home a CoreXZ machine with endstops (the homing cycle ends in "Homing cycle failed"). The configuration check reports this as `CFG_W043`.

## Parameters and conventions

Lengths are in mm and angles in degrees. Actuators are numbered as the firmware numbers them (0 alpha, 1 beta, 2 gamma, then A, B, C or extruders).

Extruders use actuator `3 + tool_id`. For example, tool 2 and the C axis both use actuator 5. The compatibility checker reports `CFG_E003` when two machine roles share an actuator on one board.

**Linear matrix.** `actuators = matrix_actuator_from_joint x joints`, one row per motor in `inputs`, one column per solver output in `outputs`. The matrix must be square and invertible. CoreXY is alpha = X + Y, beta = X - Y.

**Linear delta.** `arm_length` (rod length), `tower_radius` (horizontal distance between the two ends of a rod with the effector centred), optional `tower_radius_trim` and `tower_angle_trim_deg` per tower (towers sit at 210, 330 and 90 degrees), and `print_radius` (travel limit). `carriage_height_offset` (endstop mounting error) and `effector_offset` (tool off centre) exist only in the simulator: the firmware does not know them, so they appear as position errors, as on a real machine. Actuator positions are carriage heights.

**Rotary delta.** `delta_e` and `delta_f` (effector and base triangle sides), `delta_re` (forearm), `delta_rf` (motor arm), `delta_z_offset`, `delta_ee_offs`, `tool_offset`, `mirror_xy`, `min_angle_deg`, `max_angle_deg`. Defaults are the firmware's. Actuator positions are arm angles.

**Morgan SCARA.** `arm1_length`, `arm2_length`, `offset`, `scaling`, `undefined_limits`. The formulas are the firmware's, including its behaviour for unequal arms (the inverse is then not exact) and the clamping of the elbow near and beyond full reach, where the machine goes somewhere else than asked.

**Polar.** `radius_actuator`, `angle_actuator`, `angle_direction_sign`, `angle_zero_offset_deg`; X = r cos(angle), Y = r sin(angle). The angle is followed continuously over full turns.

**Five axis.** `arrangement` names the two rotary axes and where they are (`table_table`, `head_head`, `head_table`); `pivot_offset` is informative. The rotations themselves come from the part tree: pivot positions, joint axes and tool length. The board treats all axes as independent; there is no tool-centre-point compensation, so the G-code must already contain machine coordinates.

## Motion segments

The tool path handed to the material processes is cut into segments no longer than 0.5 mm that turn at most 1 degree. On every machine a segment also ends before any position passed would be more than 0.03 mm from the straight segment; on curved kinematics the path is subdivided along the true curve.

## Templates and limits

Bundled templates covering these types: `mill_3axis_300`, `router_1300`, `corexy_printer_250`, `laser_corexy_400`, `plotter_corexy_400`, `plotter_a3`, `delta_printer_r120`, `delta_spindle`, `mill_5axis_trunnion`, `mill_5axis_head`, `hybrid_mill_extruder`, `pick_place_scara`, `bedslinger_220`, `laser_co2_600`, `mill_atc_300`, `pick_place_gantry`, and thirteen machines of real makes and models (below).

### Named machines

Besides the generic templates, the bench ships templates for thirteen real, widely sold machines. Each is a generic template with the published travels, table, spindle or laser power and speed limits of the real machine, and a detailed model built from its published dimensions. The Smoothie axis speeds are limited to what a Smoothieboard can step, not the machine's full rapids.

| Template | Machine | Work area (X x Y x Z, mm) | Built on |
| --- | --- | --- | --- |
| `prusa_mk4s` | Prusa MK4S, FDM | 250 x 210 x 220 | `bedslinger_220` |
| `prusa_core_one` | Prusa Core One, FDM, enclosed | 250 x 220 x 270 | `corexy_printer_250` |
| `ultimaker_s5` | Ultimaker S5, FDM, 2.85 mm filament | 330 x 240 x 300 | `corexy_printer_250` |
| `glowforge_pro` | Glowforge Pro, 45 W CO2 laser | 495 x 279 | `laser_co2_600` |
| `epilog_zing_24` | Epilog Zing 24, 60 W CO2 laser | 610 x 305 | `laser_co2_600` |
| `universal_vls660` | Universal VLS6.60, 60 W CO2 laser | 813 x 457 | `laser_co2_600` |
| `trotec_speedy_400` | Trotec Speedy 400, 100 W CO2 laser | 1016 x 610 | `laser_co2_600` |
| `signstech_1060` | Signstech 1060SP, 100 W CO2 laser | 1000 x 600 | `laser_co2_600` |
| `haas_vf2` | Haas VF-2, vertical machining centre | 762 x 406 x 508 | `mill_atc_300` |
| `haas_mini_mill` | Haas Mini Mill, vertical machining centre | 406 x 356 x 381 | `mill_atc_300` |
| `tormach_pcnc_1100` | Tormach PCNC 1100 Series 3, vertical mill | 457 x 241 x 413 | `mill_3axis_300` |
| `shapeoko_5_pro` | Carbide 3D Shapeoko 5 Pro (2 x 2 ft), router | 623 x 623 x 155 | `router_1300` |
| `onefinity_journeyman` | Onefinity Journeyman, router | 1222 x 816 x 133 | `router_1300` |
| `shopbot_prsalpha` | ShopBot PRSalpha 96-48, router | 2667 x 1245 x 203 | `router_1300` |

The three vertical mills are built like the real machines: the head only moves in Z, the saddle carries the table in Y and the table slides on the saddle in X. The ShopBot's gantry runs along the long X axis. The ShopBot beam origin is one table width behind the table edge in local Y. The cutter and its tool mount inherit that offset together.

#### Model references and limits

The templates use articulated primitives. Shop images pose the moving assemblies inside their travel. The workshop centres the machine on its feet and puts its separate control electronics on the rear wall. Saved machines retain the definition they were delivered with.

- **Printers.** The [Prusa assembly guides](https://help.prusa3d.com/) show the spool support and carriage layout. The [S5 parts illustrations](https://um-support-files.ultimaker.com/spare-parts/Maintenance-Kit/UltiMaker%20S5%20-%20Maintenance%20Kit.pdf) identify the sliding blocks and paired feeds. The S5 shows two cores and moves crossed rods independently. Its bench profile retains one active extruder and the CoreXY motor mapping.
- **Lasers.** See the [Glowforge camera and laser specifications](https://ecomm-core-production.glowforge.com/tech-specs), [Epilog Zing support](https://support.epiloglaser.com/staging/laser-machine/zing/tech-specs/), [Universal dimensional drawings](https://www.pdi3d.com/v/vspfiles/files/Brochure_ULS_VLS6.60.pdf) and [Speedy brochure](https://www.troteclaser.com/static/pdf/speedy-series/2024-10-Brochure-Speedy-EN.pdf). Glowforge uses the bench Z coordinate as a material height approximation. Its lid camera is visual only.
- **Mills.** The [Haas VF-2 layout](https://legacy-aem.haascnc.com/content/dam/haascnc/pdp_feed/mld/vf-2_mld__1_2023.pdf) and [Tormach Series 3 manual](https://knowledgebase.tormach.com/pcnc-1100/pcnc-1100-series-3-machine-specifications) inform the table and head geometry. The Mini Mill table dimensions and cabinet details remain approximate.
- **Routers.** The [Shapeoko assembly manual](https://guides.carbide3d.com/files/pdf/shapeoko5pro_assembly_2.pdf) shows the hybrid table. The [Journeyman X-50 reference](https://forum.onefinitycnc.com/t/journeyman-x50-vs-upgrade/10427) describes the 50 mm tubes. The [ShopBot assembly guide](https://shopbottools.com/wp-content/uploads/2024/01/SBG00443_PRSalpha_Assembly.pdf) shows rack drives. Drive geometry is illustrative. Motion follows the firmware configuration.

Run `python3 tools/machine_models/test_named_models.py` to check regeneration, dimensions, travel limits, wall assemblies and tool position relative to the workpiece at all eight corners of each named machine’s travel.

- The bench firmware is built for six motors. A real board needs a firmware built with `rake axis=5` or `rake axis=6` for the five-axis and hybrid templates.
- Deltas refuse to move before homing unless `must_be_homed = false` in `config.ini` (firmware behaviour).
- Delta homing in the simulator rests a fraction of a millimetre high at fast homing speeds, because the firmware reads its endstops every 10 ms.
- The generated configuration sets `delta_segments_per_second = 100` for rotary delta and SCARA; without it the firmware moves those machines in curves.

## Checking a machine with a recording

Save a template as `<data_dir>/machines/<id>.toml`, then replay a recording of the same machine:

```
smoothie-bench --data-dir <data_dir> --simulate <id> --replay <recording.sbrec.zst>
```

The Web UI shows the axis positions the model derives from the recorded motor steps; the firmware's own position is shown beside it. `fixtures/streams/kin_*.sbrec.zst` are recordings of the real firmware for the non-Cartesian types, each with a `provenance.md` giving the machine and the program.
