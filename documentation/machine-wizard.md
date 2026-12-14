# Machine wizard

The guided wizard builds a machine definition from answers. Open the Machines page, press **New machine** and choose the wizard. The 3D panel and the findings update after each answer, and the draft is kept while you work.

| Step | What you answer |
| --- | --- |
| Purpose | Part size, mass and the precision you want |
| Tools | The head tool (spindle, laser, FDM extruder or servo pen lift), an optional touch probe and extra tools; an "Items your tools usually need" button lists accessories the tools imply (a CO2 laser needs air assist, exhaust, a power supply and a chiller, for example) and adds the ones you choose |
| Head layout | Where the tools sit on the head plate |
| Tool height | Height of the head tool |
| Frame | Frame class and architecture |
| Travel | Travel per axis, drive parts and endstops |
| Accessories | Accessories and where they sit |
| Wiring | Pin assignment on the board |
| First workpiece | Starting cutter; optional stock, saved with the design and offered by the Stock dialog on the Simulation page |
| Review | Summary, findings, wiring and parts CSV export, **Create machine**, **Create machine and board** or **Create and save as template** |

## Limits

- One head tool per machine, plus the touch probe. Several heads or tool changers are edited in the expert editor.
- Fans and relay loads are wired to a board output each. The coolant pump answers M8/M9; other relay loads answer M42.1/M43.1, M42.2/M43.2 and so on. All fans answer M106/M107.
- Other accessories (cameras, feeders, heaters, inputs, probes, tool setters, workholding) are drawn only and marked as such; they are not wired or simulated.
- Stock from a mesh or saved workpiece file cannot be saved with a design.
- Estimates are design aids, not proof of physical behaviour.

Which frames can be generated, how expert edits survive regeneration and how to reopen a machine are described in [Machine builder](machine-builder.md).

## Moving mass and its sources

Every axis shows a "known moving mass": the sum of the parts that move with it and have a weight from a source. These are the spindle or other tool, the gantry beam, the part you declared and the guide carriage blocks. The Travel step draws one bar per part for each axis, so you can see which parts are counted; the title says how many more parts have no known weight. Show the math lists each part with its source.

Guide carriage blocks have a sourced weight for the miniature MGN rails (HIWIN, 0.010 to 0.060 kg a block) and the HGR heavy profile rails (HIWIN HGH..CA, 0.18 to 0.88 kg a block). Other guide types, the carriage plates, the Z carriage, the table and the saddle have no sourced weight yet, so they are left out of the sum instead of guessed. The sum is therefore a lower bound, and forces and torques computed from it are too.

## Example designs

On the first step of a new machine, **Start from an example** fills every answer with one of: gantry router,
PCB mill, C-frame mill, delta printer, delta with a light spindle, diode laser gantry, CO2 laser, pen plotter.
All answers stay editable and undo restores the previous ones. `GET /api/v1/design/presets` returns them.
Designs with tool changers, two extruders, bed slinger, CoreXY, 5-axis, SCARA or part-moving delta have no
generator yet and are not offered.

## Head layout: placement and trim

In the layout step every tool on the head (head tool, probe, extra tools) is listed in a placement table; select a tool there or focus its footprint and nudge it with the arrow keys (1 mm, 5 mm with Shift). The trim checkbox saves a request to trim the plate around the tools; trimmed outlines are not computed yet, so the drawing keeps the full plate and says so.

### Motor torque check

For NEMA 17, NEMA 23 and NEMA 34 motors the wizard compares the torque the known moving mass needs with the holding torque of a reference motor of that size (for NEMA 23, the Oriental Motor PKP266D28M2, 1.398 N·m; for NEMA 34, the PKP299D45A, 6.398 N·m). The torque row on the Travel step shows the margin. If the margin is negative, the warning "motor torque low" (`WIZ_MOTOR_TORQUE_LOW`) appears. A positive margin does not prove the motor can drive the load at speed, because torque falls as speed rises. Other motor sizes have no reference torque yet and give no margin.
