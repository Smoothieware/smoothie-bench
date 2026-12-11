# Pick and place

A reduced, synthetic model. A feeder holds a count of point parts at its pick position. Turning a nozzle's vacuum on within 1 mm laterally and 0.5 mm vertically of that position picks a part; turning it off places the part at the nozzle tip. A feeder with an advance pin must be advanced (and its advance time must pass) before the next pick.

Warnings: `PNP_PICK_MISSED`, `PNP_FEEDER_EMPTY`, `PNP_FEEDER_NOT_ADVANCED`.

The `pick_place_scara` template switches the nozzle vacuum with `M10` (on) and `M11` (off). The session state reports feeder stock, the holding nozzle and released parts (`machine.parts`), and the simulation page lists the counts.

Limits: parts have no shape, mass or collision and are not drawn in 3D; placement is compared only with declared targets (below); vacuum sensors, nozzle rotation and adding placed parts to a workpiece are not implemented. Checked by machine model tests and one run in which the real firmware moves the SCARA nozzle to the tray, picks a part and places it.

## Mechanical grippers

A gripper with `jaw_range_mm = [min, max]` is a mechanical gripper: its `vacuum_pin` is the close output. It picks the part at the feeder under it if the feeder's `part_width_mm` (when given) is within the range; otherwise closing raises `PNP_GRIPPER_EMPTY_CLOSE`.

## Placement targets

A gripper can list where parts belong: `place_targets_mm = [[x, y, z], ...]`, the nozzle tip position at release in the machine frame. A release within 5 mm (lateral) of a target is compared with it: more than 0.1 mm beside it raises `PNP_PLACE_OFFSET`, more than 2 mm above it raises `PNP_DROP_HEIGHT`. A release with no target nearby is not judged. Rotation is not checked, and parts have no shape or collision.

When a feeder declares `part_width_mm`, its parts are treated as cubes of that size centred on the nozzle tip, and moving a held part into a released one raises `PNP_BODY_COLLISION` once per contact. Parts of unknown width never collide.

The gripper's `place_tolerance_mm` (default 0.1) and `max_drop_mm` (default 2) set how far a release may be from its target before `PNP_PLACE_OFFSET` or `PNP_DROP_HEIGHT` is raised.

`place_target_yaws_deg` gives the wanted part rotation about Z for each target, in the same order, measured from the orientation at the pick. A release more than `place_yaw_tolerance_deg` (default 2) away raises `PNP_PLACE_OFFSET`. Targets without an entry are not checked for rotation.

The gripper's detail line shows what it holds (`held=<feeder>`), how many parts were released, and the last release as `last=<feeder>@x,y,z yaw=<degrees>`.
