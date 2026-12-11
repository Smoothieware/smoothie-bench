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
| Accessories | Shape-only accessories and where they sit |
| Wiring | Pin assignment on the board |
| First workpiece | Starting cutter; optional stock, saved with the design and offered by the Stock dialog on the Simulation page |
| Review | Summary, findings, wiring and parts CSV export, **Create machine**, **Create machine and board** or **Create and save as template** |

## Limits

- One head tool per machine, plus the touch probe. Several heads or tool changers are edited in the expert editor.
- Accessories without a model are drawn only; they are not simulated.
- Stock from a mesh or saved workpiece file cannot be saved with a design.
- Estimates are design aids, not proof of physical behaviour.

Which frames can be generated, how expert edits survive regeneration and how to reopen a machine are described in [Machine builder](machine-builder.md).

## Example designs

On the first step of a new machine, **Start from an example** fills every answer with one of: gantry router,
PCB mill, C-frame mill, delta printer, delta with a light spindle, diode laser gantry, CO2 laser, pen plotter.
All answers stay editable and undo restores the previous ones. `GET /api/v1/design/presets` returns them.
Designs with tool changers, two extruders, bed slinger, CoreXY, 5-axis, SCARA or part-moving delta have no
generator yet and are not offered.

## Head layout: placement and trim

In the layout step every tool on the head (head tool, probe, extra tools) is listed in a placement table; select a tool there or focus its footprint and nudge it with the arrow keys (1 mm, 5 mm with Shift). The trim checkbox saves a request to trim the plate around the tools; trimmed outlines are not computed yet, so the drawing keeps the full plate and says so.
