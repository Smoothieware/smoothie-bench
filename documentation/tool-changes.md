# Tool changes

The generic six-fork mill starts with an empty spindle. Fit a probe or cutter in a fork before requesting it. The host must position the axes and operate the drawbar. A tool selection alone leaves the spindle unchanged. Machines without a changer keep using tool numbers for extruders.

The built-in six-fork mill uses synthetic active-high feedback. PE10 reports a holder in the spindle. PE11 reports a closed drawbar, including when the spindle is empty. Opening or closing takes 50 ms of simulated time. If you force PE10 low, a successful pickup still loads the holder. After 30 simulated seconds the model reports `ATC_NO_TOOL_PRESENT_SIGNAL`. Older saved machines keep their existing wiring.

With the machine off, drag a cutter from its pocket to the spindle in Machine View. The workshop clears the saved pocket. Undo puts the same item back in its original pocket. Redo moves it to the spindle again.

During an automatic exchange, the simulator reserves the original pocket for the returning holder. In a machine snapshot, check `tool.assemblies` for the purchase (`workshop_item_id`), its home (`slot_id`) and its current location (`owner`). Two purchases of the same cutter share a tool type but have different purchase identifiers.

The camera scene names each identified fork assembly by its purchase-derived assembly identifier. For example, `tool/assembly:item_6/groove` follows the holder from its fork to the spindle. Its centre sits 46 mm above the cutter end or probe ball centre. Camera images approximate the curved taper with short cylinders.

The rack rides on the Y carriage. Its six centres run from X40 to X260 at 44 mm intervals. At Y285 the selected fork is under the spindle. Slide Z−52 puts the nominal tip at −92 mm and the holder groove at −46 mm. The transfer tolerance is 0.25 mm radially and 0.1 mm vertically.

After clamping, move towards smaller Y by at least 35 mm before lifting. The pilot moves from Y285 to Y240. For a return, slide the holder back into the opening at groove height. Open the drawbar and raise the empty socket at least 49 mm before traversing. These dimensions describe the simulated fork and holder.

If the simulator reports `ATC_INTERFERENCE`, stop the spindle. The warning prevents cutting but leaves the axes under board control.

- If the socket approached a stored holder sideways, retrace the approach until clear. Open the drawbar and descend vertically over the pull stud.
- If the holder lifted through the jaws or the socket moved sideways during withdrawal, return to the same seat and retry the exit.

## Tool numbers and pockets

Each built-in changer has a `selection` table. Its `numbers` table maps pocket identifiers to controller tool numbers. Use a distinct non-negative number for each pocket and a separate `unload` value. Moving a row in the definition leaves its number unchanged.

On the six-fork mill, tool numbers 1 through 6 select the six pockets and 0 requests an empty spindle. On both Makera racks, 0 selects the wireless probe and −1 reports an empty collet. A selection or unload record alone cannot transfer a holder on a drawbar machine. Older definitions without this table retain their original numbering.

## Logical changes for legacy configurations

With `sequence_hint = "tool_change_record"` the tool changes as soon as the record arrives. Warnings: `ATC_TOOL_NOT_FOUND` (the slot is empty or missing; the loaded tool stays), `ATC_SPINDLE_RUNNING` (a different tool selected while the spindle is commanded on), `ATC_MANUAL_CHANGE_WAIT` (a manual-pause changer; the loaded tool stays until the drawbar clamps, which loads the requested slot's tool, or until a hand load).

## Drawbar cycle

With `sequence_hint = "drawbar_cycle"` and a `drawbar_pin`, `M6` only records the wanted tool. Your host or macro positions the spindle at a slot. The generated board configuration uses `M64` to open the drawbar and `M65` to close it.

On the six-fork mill, keep the axes still during each stroke. Full travel takes 50 ms of simulated time in this synthetic model. The pilot waits 100 ms. Reversing the output partway through a stroke reverses motion from that position. The holder changes hands only at the end of travel. The changer peripheral value is 0 when closed and 1 when fully open.

If the six-fork mill picks up the wrong holder, the presence signal still turns on. The spindle holds the actual assembly and the simulator blocks cutting while the selected number disagrees with its home pocket. A controller reset preserves that mismatch. Return the holder and pick up the requested one, or select the number of the holder you intend to keep.

The changer settings include `slot_tolerance_mm` (default 1.5), `release_move_tolerance_mm` (default 2) and `tool_present_timeout_s` (default 30).

Warnings: `ATC_SPINDLE_RUNNING`, `ATC_WRONG_SLOT` (released away from the tool's own slot, or picked a different slot than selected), `ATC_SLOT_OCCUPIED`, `ATC_TOOL_NOT_FOUND`, `ATC_CLAMP_WITHOUT_TOOL`, `ATC_MOVE_WHILE_RELEASED` (the tool is dropped), `ATC_NO_TOOL_PRESENT_SIGNAL` (only when a user holds the tool-present input inactive).

Inputs of kind `tool_present` and `tool_clamped` follow the spindle's content and the drawbar.

## Machine variants

The manufacturer references identify the equipment each template represents. The simulation cannot establish whether a motion is safe on real hardware.

| Template | Manufacturer reference | Limits of the model |
|---|---|---|
| Haas Mini Mill | The [Mini Mill service manual](https://haascnc.com/service/online-manuals/mm-super-mm---service-manual/mm-super-mm---umbrella-tool-changer.html) shows a shuttle carrying the umbrella carousel to the spindle and describes the ten-pocket sensor arrangement. | The 240 mm radius is synthetic. The current model does not simulate shuttle travel. |
| Haas VF-2 | The [small VF series brochure](https://haascnc.com/content/dam/haascnc/machines/vertical-mills/vf-series/assets/Vertical_VFSeriesSmall.pdf#page=2) lists a standard 20-station carousel and separate side-mount options. Haas also publishes a [20-pocket 40-taper umbrella drawing](https://haascnc.com/content/dam/haascnc/en/service/diagrams/exploded-view-diagrams/umbrella-tool-changer---20-pocket---40-taper.pdf#page=2). | The template combines a synthetic 330 mm radius with a 12,000 rpm spindle. Its side-mount label and straight row of transfer coordinates do not establish the mechanism. |
| Makera Carvera | [Makera’s Carvera specifications](https://www.makera.com/products/carvera) list six tools. | The model uses a separate probe position. The shapes and gripping clearances remain unverified. |
| Makera A1S ATC | [Makera’s model comparison](https://www.makera.com/products/makera-a1s-desktop-cnc) lists twelve positions and an optional wireless probe. | The extra probe position, front row, 22 mm spacing and Carvera-derived actuator are simulation assumptions. |

## Limits

Only the first changer of a machine runs. The Haas templates still use logical tool changes. Switching a carousel to `drawbar_cycle` cannot make its row of coordinates into a physical magazine. The simulator reports `ATC_INDEX_UNAVAILABLE` when the drawbar needs a presented pocket. It does not simulate carousel indexing or shuttle travel.

The drawbar checks horizontal and vertical errors separately. The vertical limit defaults to `slot_tolerance_mm` unless the fork specifies `axial_mm`. Excess height error raises `ATC_DEPTH` and leaves the tool with its current owner. The six-fork inventory records the release point of a dropped assembly. The model does not yet calculate where it lands. Air blast and tool length compensation remain unsupported.

Checked by machine model tests and real-firmware runs of `M6 T0` and `M6 T1` and of a drawbar release, empty clamp and pick-up on a mill with a one-slot rack.

## Cutter wear

A tool in the library may declare `life_mm3`, the volume of aluminium it removes before it is worn out (harder materials use it up faster), and `worn_radius_loss_mm`, how much radius it has lost by then (default 0). `MILL_TOOL_WORN` is raised with less than 10 % of the life left, and the cutter cuts narrower in steps of 0.005 mm of radius. Wear is counted per session and is not written back to the library. These are synthetic values, not data about any real tool.

The simulation page’s **Wear and use** panel shows cutter wear in aluminium-equivalent mm³, pen coverage in mm² and laser beam hours. Pen and laser counts restart when you load a workpiece.

For a fitted cutter, the panel lists the tool type followed by its assembly identifier. For example, `endmill_3mm_2f:assembly:item_10` records only the work done by that purchase. The milling process saves these totals in its checkpoint. Saving one assembly’s wear to the shared cutter type would affect every copy, so **Save wear to the tool library** applies only to individual library tools without assembly identifiers.

A tool carried away by an open spindle is listed in the changer's detail line as `dropped=<tool>@x,y,z` (machine frame, mm). It is not drawn in 3D.
