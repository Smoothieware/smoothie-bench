# Tool changes

On a machine whose definition has a tool changer, `M6 T<n>` from the firmware loads the tool in the changer's `n`th slot, and `T0` empties the spindle. Milling and probing then use that tool. Machines without a changer keep using tool numbers for extruders.

## Immediate changes (default)

With `sequence_hint = "tool_change_record"` the tool changes as soon as the record arrives. Warnings: `ATC_TOOL_NOT_FOUND` (the slot is empty or missing; the loaded tool stays), `ATC_SPINDLE_RUNNING` (a different tool selected while the spindle is commanded on), `ATC_MANUAL_CHANGE_WAIT` (a manual-pause changer; the loaded tool stays until the drawbar clamps, which loads the requested slot's tool, or until a hand load).

## Drawbar cycle

With `sequence_hint = "drawbar_cycle"` and a `drawbar_pin`, `M6` only records the wanted tool. The tool moves when the drawbar output switches while your macro or host software positions the spindle over a slot: switching it on releases the tool into the slot, switching it off clamps whatever the slot holds. A generated board configuration switches the drawbar with `M64` (open) and `M65` (close). `slot_tolerance_mm` (default 1.5), `release_move_tolerance_mm` (default 2) and `tool_present_timeout_s` (default 30) can be set on the changer.

Warnings: `ATC_SPINDLE_RUNNING`, `ATC_WRONG_SLOT` (released away from the tool's own slot, or picked a different slot than selected), `ATC_SLOT_OCCUPIED`, `ATC_TOOL_NOT_FOUND`, `ATC_CLAMP_WITHOUT_TOOL`, `ATC_MOVE_WHILE_RELEASED` (the tool is dropped), `ATC_NO_TOOL_PRESENT_SIGNAL` (only when a user holds the tool-present input inactive).

Inputs of kind `tool_present` and `tool_clamped` follow the spindle's content and the drawbar.

## Limits

A changer is a rack, drawer, carousel, turret or manual pause; the kind only changes the proposed slot layout (a drawer is a row along Y, a turret a compact circle), not the simulated sequence. Only the first changer of a machine is run. Slot positions are compared in the machine XY plane; the height over a slot is not checked. A dropped tool disappears instead of lying on the table. Air blast, carousel rotation, tool sequences inferred without a drawbar, and tool length offsets are not simulated.

Checked by machine model tests and real-firmware runs of `M6 T0` and `M6 T1` and of a drawbar release, empty clamp and pick-up on a mill with a one-slot rack.

## Cutter wear

A tool in the library may declare `life_mm3`, the volume of aluminium it removes before it is worn out (harder materials use it up faster), and `worn_radius_loss_mm`, how much radius it has lost by then (default 0). `MILL_TOOL_WORN` is raised with less than 10 % of the life left, and the cutter cuts narrower in steps of 0.005 mm of radius. Wear is counted per session and is not written back to the library. These are synthetic values, not data about any real tool.

The simulation page's "Wear and use" panel, fed by the snapshot's `consumables`, shows what the current workpiece has used: each worn cutter (aluminium-equivalent mm³ against its declared life), each pen (inked mm²) and the laser beam hours. Pen and laser counts start again when a workpiece is loaded; cutter wear stays until the simulation is restarted. None of it is saved to the tool library.

A tool carried away by an open spindle is listed in the changer's detail line as `dropped=<tool>@x,y,z` (machine frame, mm). It is not drawn in 3D.
