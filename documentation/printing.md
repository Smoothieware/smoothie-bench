# FDM printing

smoothie-bench simulates fused-filament printing on the same tri-dexel workpiece that milling uses, so a machine can mill a part, print on it and mill it again. This page explains what the extrusion model does, what it reports and where its limits are. It is a development aid: the numbers are a predictable model, not a prediction of a real print's quality.

## What you need

- A machine definition with an `extruder` peripheral (`actuator`, `filament_diameter_mm`, `nozzle_diameter_mm`, `hotend`, `min_extrusion_temp_c`, `spool`, `tool_mount`) and a `hotend` heater. The `corexy_printer_250` template has one; `fixtures/machines/mill_print_300.toml` is a mill with a hot end beside its spindle.
- A workpiece. For a print on an empty plate, create an `empty` stock (`"shape": { "kind": "empty", "size_mm": [x, y, z] }`): its bottom face is the build plate. For a print on a part, use a `box` or `cylinder` stock as for milling.

The simulator starts one extrusion process per extruder when the machine is configured. Each process follows the nozzle (the extruder's tool mount, placed from the active tool's mount by the definition's offsets) and the extruder actuator's feed.

## How a bead is placed

For each motion segment with a positive extruder feed:

1. **Temperature gate.** The hot-end temperature the firmware last reported is compared with the material's print properties (`min_extrude_temp_c`, recommended range, bed minimum; built in for PLA, ABS and PETG). Below the minimum nothing is deposited and `FDM_COLD_EXTRUSION` is raised; a cold feed longer than 2 s also raises `FDM_FILAMENT_GRIND`. Feeding before any temperature report deposits as if hot and raises `FDM_TEMP_UNKNOWN`.
2. **Layer height.** The height `h` is the distance from the nozzle tip down to the surface below it (the workpiece's exact top there, or the plate), clamped to 0.2 to 0.9 times the nozzle diameter.
3. **Bead width.** The bead is a stadium of height `h` whose area equals the filament volume fed per mm of path: `w = A / h + h (1 - pi / 4)`. Widths outside 0.5 to 2.5 times the nozzle diameter are clamped and raise `FDM_FLOW_CLAMPED`; above the range only the part of the volume that fits is placed.
4. **Deposit.** The bead profile is revolved around the nozzle axis and swept along the segment, its bottom at the surface below. The swept volume is added to the workpiece as a union: material already there stays, so a bead laid on a milled floor fuses with it without a gap. Deposited intervals carry the spool's material and the `DEPOSITED` flag.

Retractions (negative feed) are counted, not deposited.

**Whole motor steps.** A real extruder feeds in whole motor steps (with the bundled printer, one step every 0.3 mm of path or so), so most short motion segments between two steps feed nothing. The process keeps the path since the previous step and lays each step's volume over that path plus the step's own segment, so the bead keeps its width instead of a step's volume being squeezed onto a sliver of path. The kept path is limited to what one step can cover at the narrowest allowed bead; anything older, and any path before a height change, a retraction or a pause, counts as travel (checked with `FDM_TRAVEL_THROUGH_PART`).

**`E` units.** The `config.ini` the bench generates sets `filament_diameter` on each extruder, which makes Smoothie read `E` as a volume in mm³ (volumetric extrusion), not as millimetres of filament. Slicer G-code written for millimetres of filament must either be converted or run on a card without `filament_diameter`.

## Checks

| Code | When |
| --- | --- |
| `FDM_FIRST_LAYER_FLOATING` | Nothing is below the nozzle and the gap to the plate is between 2 and 6 layer heights. |
| `FDM_UNSUPPORTED_BEAD` | A bead longer than `max_bridge_mm` (20 mm) has more than 40 % of its length over air. |
| `FDM_OVERLAP_HIGH` | Much of the commanded volume landed on existing material. |
| `FDM_NOZZLE_DRAGGING`, `FDM_TRAVEL_THROUGH_PART` | The nozzle moves through printed material. |
| `FDM_FILAMENT_LOW`, `FDM_FILAMENT_RUNOUT` | The spool is under 10 %, or empty (nothing is deposited after runout). |
| `FDM_TEMP_LOW`, `FDM_OVERTEMP`, `FDM_BED_TEMP_LOW` | Hot end below the recommended range or above its maximum; bed below the material's adhesion minimum. |

## What the API and UI show

Each snapshot carries `extruders`: per extruder the spool material, filament left (mm and g), whether it ran out, filament fed, commanded and deposited volume, beads, last layer height, and the hot-end and bed temperatures. The Simulation page shows them in the Extrusion panel (filament gauge, temperatures, layer height). Its **Layer view** hides the workpiece above a chosen height and steps one layer at a time, so a print can be inspected layer by layer.

## Laser and plotter layers

The workpiece also holds two surface layers used by later processes: a dose layer (energy per area, for lasers) and a plotter layer (ink coverage). They are applied through `LayerOp` edits and published as dose tile records (`fixtures/formats/sbtl_v2_dose.bin`). No machine process writes them yet.

## Limits

- The 3D view draws the workpiece's top surface per column with one colour per workpiece; a printed region on a milled part is not drawn in a separate colour.
- The layer view clips the top-surface mesh, so it shows a cut outline, not filled cross-sections.
- Layer edits are not in the op log: a workpiece rebuilt at another pitch or saved as `.sbwp` loses its dose and plotter layers.
- There is no API to replace a spool yet; restart the session for a full spool.
- Print quality effects (ooze, stringing, warping, cooling) are not modelled.
